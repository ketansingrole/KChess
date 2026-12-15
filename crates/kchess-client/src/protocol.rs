use kchess_contracts::said::Said;
use kchess_contracts::{CoreError, ErrorKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::{Arc, LazyLock};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

#[doc(hidden)]
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
pub const MOST_PENDING_CALLS: usize = 4096;

const PER_CONNECTION: usize = 4 * MAX_FRAME;
static CALL_BYTES: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(8 * PER_CONNECTION)));

#[derive(Clone)]
pub struct CallBudget(Arc<Semaphore>);

impl Default for CallBudget {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(PER_CONNECTION)))
    }
}

#[derive(Debug)]
pub struct Charge {
    connection: OwnedSemaphorePermit,
    _process: OwnedSemaphorePermit,
}

impl Charge {
    pub(crate) fn bytes(&self) -> usize {
        self.connection.num_permits()
    }
}

impl CallBudget {
    #[cfg(test)]
    pub(crate) fn available(&self) -> usize {
        self.0.available_permits()
    }

    pub fn reserve(&self, method: &str, args: &[Value]) -> Option<Charge> {
        let bytes = method.len() + args.iter().map(retained).sum::<usize>();
        self.reserve_bytes(bytes)
    }

    pub fn reserve_frame(&self, frame: &Frame) -> Option<Charge> {
        match frame {
            Frame::Event { name, payload } => self.reserve(name, std::slice::from_ref(payload)),
            Frame::Result { answer, .. } => self.reserve_answer(answer),
            _ => self.reserve_bytes(size_of::<Frame>()),
        }
    }

    pub fn reserve_answer(&self, answer: &Answer) -> Option<Charge> {
        let bytes = match answer {
            Answer::Value { value } => retained(value),
            Answer::Failed {
                error,
                detail,
                said,
                ..
            } => {
                error.capacity()
                    + detail.as_ref().map_or(0, String::capacity)
                    + serde_json::to_vec(said).ok()?.len()
            }
        };
        self.reserve_bytes(bytes + size_of::<Answer>())
    }

    fn reserve_bytes(&self, bytes: usize) -> Option<Charge> {
        let count = u32::try_from(bytes).ok()?;
        Some(Charge {
            connection: Arc::clone(&self.0).try_acquire_many_owned(count).ok()?,
            _process: Arc::clone(&CALL_BYTES).try_acquire_many_owned(count).ok()?,
        })
    }
}

fn retained(value: &Value) -> usize {
    size_of::<Value>()
        + match value {
            Value::String(text) => text.capacity(),
            Value::Array(items) => items.iter().map(retained).sum(),
            Value::Object(fields) => fields
                .iter()
                .map(|(key, item)| size_of::<String>() + key.capacity() + retained(item))
                .sum(),
            _ => 0,
        }
}

pub use kchess_contracts::Capability;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct ClientSummary {
    pub kind: String,
    pub release: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RefuseReason {
    Version,
    Unauthorized,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Frame {
    #[serde(rename_all = "camelCase")]
    Hello {
        token: String,
        kind: String,
        release: String,
        protocol: String,
        capabilities: Vec<Capability>,
    },
    #[serde(rename_all = "camelCase")]
    Welcome {
        connection: u64,
        release: String,
        protocol: String,
    },
    #[serde(rename_all = "camelCase")]
    Refuse {
        reason: RefuseReason,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<kchess_contracts::said::Said>,
        sole: bool,
        clients: Vec<ClientSummary>,
    },
    Call {
        id: u64,
        method: String,
        args: Vec<Value>,
    },
    Result {
        id: u64,
        #[serde(flatten)]
        answer: Answer,
    },
    Cancel {
        id: u64,
    },
    Event {
        name: String,
        payload: Value,
    },
    Focus {
        focused: bool,
    },
    Suspend,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Answer {
    Value {
        value: Value,
    },
    Failed {
        error: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<Said>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<ErrorKind>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        aborted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

impl Answer {
    #[doc(hidden)]
    pub fn into_result(self) -> Result<Value, CoreError> {
        match self {
            Answer::Value { value } => Ok(value),
            Answer::Failed {
                error,
                said,
                kind,
                aborted,
                detail,
            } => {
                let said = said.unwrap_or_else(|| Said::data(error.clone()));
                let mut failure = if aborted {
                    CoreError::aborted(said)
                } else {
                    CoreError::new(said)
                };
                failure.message = error;
                failure.kind = kind;
                failure.detail = detail;
                Err(failure)
            }
        }
    }
}

impl From<Result<Value, CoreError>> for Answer {
    fn from(answer: Result<Value, CoreError>) -> Answer {
        match answer {
            Ok(value) => Answer::Value { value },
            Err(cause) => Answer::from(cause),
        }
    }
}

impl From<CoreError> for Answer {
    fn from(cause: CoreError) -> Answer {
        Answer::Failed {
            error: cause.message,
            said: Some(cause.said),
            kind: cause.kind,
            aborted: cause.aborted,
            detail: cause.detail,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "start", rename_all = "camelCase")]
pub enum StartReport {
    Ready,
    AlreadyRunning,
    Failed {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<kchess_contracts::said::Said>,
    },
}

impl StartReport {
    pub fn failed(said: kchess_contracts::said::Said) -> StartReport {
        StartReport::Failed {
            message: said.english(),
            said: Some(said),
        }
    }

    pub fn said(&self) -> Option<kchess_contracts::said::Said> {
        match self {
            StartReport::Failed {
                said: Some(said), ..
            } => Some(said.clone()),
            StartReport::Failed {
                message,
                said: None,
            } => Some(kchess_contracts::said::Said::data(message.clone())),
            StartReport::Ready | StartReport::AlreadyRunning => None,
        }
    }

    pub fn line(&self) -> String {
        let mut line = serde_json::to_string(self).unwrap_or_else(|_| {
            String::from(
                r#"{"start":"failed","message":"The KChess core could not say it started.","said":{"id":"core-the-kchess-core-could-not-say-it-started"}}"#,
            )
        });
        line.push('\n');
        line
    }

    pub fn read(line: &str) -> Option<StartReport> {
        serde_json::from_str(line.trim()).ok()
    }
}

pub fn release() -> String {
    env!("KCHESS_RELEASE").to_string()
}

pub fn protocol() -> String {
    fingerprint(
        &frames(),
        kchess_contracts::core_api::METHODS,
        kchess_contracts::wire::SCHEMA,
    )
}

fn frames() -> String {
    serde_json::to_string(&schemars::schema_for!(Frame)).unwrap_or_default()
}

fn fingerprint(
    frames: &str,
    methods: &[kchess_contracts::core_api::Method],
    schema: &str,
) -> String {
    let mut hash = Sha256::new();
    let mut add = |part: &str| {
        hash.update(part.as_bytes());
        hash.update([0]);
    };
    add(frames);
    for method in methods {
        add(method.name);
        for param in method.params {
            add(param.name);
            add(if param.optional { "?" } else { "" });
            add(param.ty);
        }
        add(")");
        add(method.answer);
    }
    for name in kchess_contracts::CoreEvent::NAMES {
        add(name);
    }
    for kind in kchess_contracts::ErrorKind::ALL {
        add(kind.as_str());
    }
    for line in schema.lines() {
        add(line);
    }
    kchess_delta::hex(&hash.finalize()[..8])
}

pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> std::io::Result<Option<Frame>> {
    read_frame_within(reader, MAX_FRAME).await
}

pub const MAX_HELLO: usize = 64 * 1024;

pub async fn read_frame_within<R: AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> std::io::Result<Option<Frame>> {
    let mut length = [0u8; 4];
    match reader.read_exact(&mut length).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_be_bytes(length) as usize;
    if length > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a frame of {length} bytes is over the limit"),
        ));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    frame: &Frame,
) -> std::io::Result<()> {
    let mut bytes = vec![0u8; 4];
    serde_json::to_writer(&mut bytes, frame)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let body = bytes.len() - 4;
    if body > MAX_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a frame of {body} bytes is over the limit"),
        ));
    }
    let length = u32::try_from(body)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    bytes[..4].copy_from_slice(&length.to_be_bytes());
    writer.write_all(&bytes).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn event_and_result_bytes_are_held_until_the_consumer_releases_them() {
        let event = Frame::Event {
            name: "update".into(),
            payload: json!("x".repeat(800)),
        };
        let answer = Frame::Result {
            id: 1,
            answer: Ok(json!("x".repeat(800))).into(),
        };
        let budget = CallBudget(Arc::new(Semaphore::new(1500)));
        let held = budget.reserve_frame(&event).unwrap();
        assert!(budget.reserve_frame(&answer).is_none());
        drop(held);
        let held = budget.reserve_frame(&answer).unwrap();
        assert!(budget.reserve_frame(&event).is_none());
        drop(held);
        assert_eq!(budget.0.available_permits(), 1500);
    }

    #[test]
    fn a_large_call_keeps_its_share_of_memory_until_released() {
        let args = [json!({"games": ["first", "second"]})];
        let available = retained(&args[0]) + "import".len();
        let budget = CallBudget(Arc::new(Semaphore::new(available)));
        let held = budget.reserve("import", &args).unwrap();
        assert!(budget.reserve("usage", &[]).is_none());
        drop(held);
        assert!(budget.reserve("import", &args).is_some());
    }

    #[test]
    fn a_start_report_is_one_line_read_back_as_it_was_written() {
        for report in [
            StartReport::Ready,
            StartReport::AlreadyRunning,
            StartReport::failed(kchess_contracts::said::file_problem(
                "Could not lock the profile.",
                kchess_contracts::said::Said::data("Not a directory"),
            )),
        ] {
            let line = report.line();
            assert_eq!(line.matches('\n').count(), 1, "{line}");
            assert!(line.ends_with('\n'));
            assert_eq!(StartReport::read(&line), Some(report));
        }
        assert_eq!(StartReport::read("Serving /tmp/profile"), None);
    }

    #[tokio::test]
    async fn frames_round_trip_and_oversized_ones_are_refused() {
        let (mut client, mut service) = tokio::io::duplex(1024);
        let call = Frame::Call {
            id: 7,
            method: "library".into(),
            args: vec![json!(1)],
        };
        write_frame(&mut client, &call).await.expect("written");
        assert_eq!(read_frame(&mut service).await.expect("read"), Some(call));

        let mut oversized = (MAX_FRAME as u32 + 1).to_be_bytes().to_vec();
        oversized.extend_from_slice(b"{}");
        tokio::io::AsyncWriteExt::write_all(&mut client, &oversized)
            .await
            .expect("written");
        assert!(read_frame(&mut service).await.is_err());
    }

    #[tokio::test]
    async fn a_closed_connection_reads_as_none() {
        let (client, mut service) = tokio::io::duplex(64);
        drop(client);
        assert_eq!(read_frame(&mut service).await.expect("read"), None);
    }

    #[test]
    fn a_null_answer_reads_back_as_null() {
        let text = json!({ "type": "result", "id": 5, "value": null });
        let Frame::Result { answer, .. } = serde_json::from_value(text).expect("frame") else {
            panic!("a result");
        };
        assert_eq!(answer.into_result(), Ok(Value::Null));
    }

    #[test]
    fn a_failure_carries_its_kind() {
        let refused = Frame::Result {
            id: 2,
            answer: CoreError::new(kchess_contracts::said::Said::data(
                "This game cannot be played with the Board API.",
            ))
            .with_kind(ErrorKind::Refused)
            .into(),
        };
        let text = serde_json::to_string(&refused).expect("json");
        assert!(text.contains(r#""kind":"refused""#), "{text}");
        let Frame::Result { answer, .. } = serde_json::from_str(&text).expect("frame") else {
            panic!("a result");
        };
        let cause = answer.into_result().unwrap_err();
        assert_eq!(cause.kind, Some(ErrorKind::Refused));
        assert!(!cause.aborted);
        let plain: Frame =
            serde_json::from_value(json!({ "type": "result", "id": 3, "error": "No." }))
                .expect("frame");
        let Frame::Result { answer, .. } = plain else {
            panic!("a result");
        };
        assert_eq!(
            answer.into_result(),
            Err(CoreError::new(kchess_contracts::said::Said::data("No.")))
        );
    }

    #[test]
    fn a_failures_cause_crosses_apart_from_its_message() {
        let failed = Frame::Result {
            id: 5,
            answer: CoreError::wrap(
                kchess_contracts::said::Said::data("Could not save the games."),
                "No space left on device (os error 28)",
            )
            .with_kind(ErrorKind::Unavailable)
            .into(),
        };
        let text = serde_json::to_value(&failed).expect("json");
        assert_eq!(
            text,
            json!({
                "type": "result",
                "id": 5,
                "error": "Could not save the games.",
                "said": { "id": "said-data", "args": { "text": "Could not save the games." } },
                "kind": "unavailable",
                "detail": "No space left on device (os error 28)",
            })
        );
        let read: Frame = serde_json::from_value(text).expect("frame");
        assert_eq!(read, failed);
        let Frame::Result { answer, .. } = read else {
            panic!("a result");
        };
        let cause = answer.into_result().unwrap_err();
        assert_eq!(
            cause,
            CoreError::wrap(
                kchess_contracts::said::Said::data("Could not save the games."),
                "No space left on device (os error 28)"
            )
            .with_kind(ErrorKind::Unavailable)
        );
        assert_eq!(cause.to_string(), "Could not save the games.");
        let plain = serde_json::to_value(Frame::Result {
            id: 6,
            answer: CoreError::new(kchess_contracts::said::Said::data("No.")).into(),
        })
        .expect("json");
        assert_eq!(
            plain,
            json!({
                "type": "result",
                "id": 6,
                "error": "No.",
                "said": { "id": "said-data", "args": { "text": "No." } },
            })
        );
    }

    #[test]
    fn a_cancellation_crosses_as_one() {
        let cancelled = Frame::Result {
            id: 4,
            answer: CoreError::aborted(kchess_contracts::said::THIS_OPERATION_WAS_ABORTED).into(),
        };
        let text = serde_json::to_value(&cancelled).expect("json");
        assert_eq!(text["aborted"], json!(true));
        let Frame::Result { answer, .. } = serde_json::from_value(text).expect("frame") else {
            panic!("a result");
        };
        assert!(answer.into_result().unwrap_err().aborted);
    }

    #[tokio::test]
    async fn a_broken_connection_is_an_error() {
        struct Broken;
        impl AsyncRead for Broken {
            fn poll_read(
                self: std::pin::Pin<&mut Self>,
                _: &mut std::task::Context<'_>,
                _: &mut tokio::io::ReadBuf<'_>,
            ) -> std::task::Poll<std::io::Result<()>> {
                std::task::Poll::Ready(Err(std::io::ErrorKind::ConnectionReset.into()))
            }
        }
        assert!(read_frame(&mut Broken).await.is_err());
    }

    #[test]
    fn the_protocol_covers_answer_and_argument_types() {
        use kchess_contracts::core_api::{Method, Param};
        let method = |answer: &'static str, ty: &'static str| Method {
            name: "clearRepertoireMisses",
            doc: "",
            params: Box::leak(Box::new([Param {
                name: "key",
                optional: false,
                ty,
            }])),
            assist: None,
            writes: &[],
            reads: &[],
            answer,
        };
        let schema = kchess_contracts::wire::SCHEMA;
        let frames = frames();
        let before = fingerprint(
            &frames,
            &[method("RepertoireMisses", "RepertoireKey")],
            schema,
        );
        assert_ne!(
            before,
            fingerprint(&frames, &[method("ClearedMisses", "RepertoireKey")], schema)
        );
        assert_ne!(
            before,
            fingerprint(&frames, &[method("RepertoireMisses", "String")], schema)
        );
    }

    #[test]
    fn the_protocol_covers_the_wire_schema() {
        let methods = kchess_contracts::core_api::METHODS;
        let schema = kchess_contracts::wire::SCHEMA;
        let renamed = schema.replacen("\"needsReconnect\"", "\"mustReconnect\"", 1);
        assert_ne!(renamed, schema, "the schema names needsReconnect");
        let frames = frames();
        assert_ne!(
            fingerprint(&frames, methods, schema),
            fingerprint(&frames, methods, &renamed)
        );
        assert_eq!(
            fingerprint(&frames, methods, schema),
            fingerprint(&frames, methods, &schema.replace('\n', "\r\n"))
        );
        assert_eq!(protocol(), fingerprint(&frames, methods, schema));
    }

    #[test]
    fn the_protocol_covers_the_frames() {
        let methods = kchess_contracts::core_api::METHODS;
        let schema = kchess_contracts::wire::SCHEMA;
        let frames = frames();
        for name in ["hello", "result", "aborted", "capabilities", "suspend"] {
            assert!(frames.contains(&format!("\"{name}\"")), "{name}: {frames}");
        }
        let renamed = frames.replacen("\"aborted\"", "\"cancelled\"", 1);
        assert_ne!(
            fingerprint(&frames, methods, schema),
            fingerprint(&renamed, methods, schema)
        );
    }
}
