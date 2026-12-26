use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt as _;
use kchess_contracts::check::LICHESS_PICTURE_HOSTS;
use kchess_contracts::error::{CoreError, ErrorKind, Result};
use kchess_contracts::types::{LichessPicture, PictureFormat, UsageKind};
use reqwest::Url;
use tokio_util::sync::CancellationToken;

use super::client::http_client_builder;
use super::policy::{Admitted, Lane, Policy};
use crate::host::Host;
use crate::usage::Meter;

pub const MAX_PICTURE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PICTURE_REDIRECTS: usize = 3;

pub fn client_builder() -> reqwest::ClientBuilder {
    http_client_builder().redirect(reqwest::redirect::Policy::none())
}

pub fn on_lichess(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url
            .host_str()
            .is_some_and(|host| LICHESS_PICTURE_HOSTS.contains(&host))
}

pub fn format_of(bytes: &[u8]) -> Option<PictureFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(PictureFormat::Png),
        [0xff, 0xd8, 0xff, ..] => Some(PictureFormat::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(PictureFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(PictureFormat::Webp),
        _ => None,
    }
}

#[derive(Clone)]
pub struct Pictures {
    policy: Arc<Policy>,
    stand_in: Option<Url>,
}

fn unavailable(url: &Url, why: impl std::fmt::Display) -> CoreError {
    CoreError::wrap(
        kchess_contracts::said::LICHESS_DID_NOT_SEND_THIS_PICTURE,
        format_args!("{url}: {why}"),
    )
    .with_kind(ErrorKind::Unavailable)
}

impl Pictures {
    pub fn new(
        host: Arc<dyn Host>,
        meter: Arc<dyn Meter>,
        http: crate::net::Http,
        lifetime: CancellationToken,
        origin: Option<&str>,
    ) -> Pictures {
        let stand_in = origin
            .and_then(|origin| Url::parse(origin).ok())
            .filter(|origin| !on_lichess(origin));
        Pictures {
            policy: Policy::for_pictures(host, meter, http, lifetime),
            stand_in,
        }
    }

    fn routed(&self, url: &Url) -> Url {
        let Some(stand_in) = &self.stand_in else {
            return url.clone();
        };
        let mut at = stand_in.clone();
        at.set_path(url.path());
        at.set_query(url.query());
        at
    }

    pub async fn fetch(&self, address: &str) -> Result<LichessPicture> {
        let mut url = Url::parse(address).ok().filter(on_lichess).ok_or_else(|| {
            CoreError::new(kchess_contracts::said::CHECK_NOT_A_PICTURE_ON_LICHESS)
                .with_kind(ErrorKind::Refused)
        })?;
        let usage = self.policy.usage("", UsageKind::Watch);
        let cancel = self.policy.lifetime().clone();
        for _ in 0..=MAX_PICTURE_REDIRECTS {
            let request = self
                .policy
                .http()
                .get(self.routed(&url))
                .build()
                .map_err(|cause| {
                    CoreError::caused_by(kchess_contracts::said::INVALID_LICHESS_REQUEST, cause)
                })?;
            let Admitted { response, hold } = self
                .policy
                .send(request, Lane::Background, &usage, &cancel)
                .await?;
            let status = response.status();
            if status.is_redirection() {
                let next = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|location| location.to_str().ok())
                    .and_then(|location| url.join(location).ok())
                    .ok_or_else(|| {
                        unavailable(&url, format_args!("{status} with nowhere to go"))
                    })?;
                if !on_lichess(&next) {
                    return Err(unavailable(
                        &url,
                        format_args!("{status} to {next}, off Lichess's hosts"),
                    ));
                }
                url = next;
                continue;
            }
            if !status.is_success() {
                return Err(unavailable(&url, status));
            }
            let read =
                tokio::time::timeout(self.policy.timeout(), self.read(response, &usage, &url))
                    .await
                    .unwrap_or_else(|_| Err(super::policy::timed_out()));
            drop(hold);
            return read;
        }
        Err(unavailable(
            &url,
            format_args!("more than {MAX_PICTURE_REDIRECTS} redirects"),
        ))
    }

    async fn read(
        &self,
        response: reqwest::Response,
        usage: &super::policy::Usage,
        url: &Url,
    ) -> Result<LichessPicture> {
        let too_large = || unavailable(url, format_args!("over {MAX_PICTURE_BYTES} bytes"));
        if response
            .content_length()
            .is_some_and(|length| length > MAX_PICTURE_BYTES as u64)
        {
            return Err(too_large());
        }
        let mut body = std::pin::pin!(self.policy.metered(response.bytes_stream(), usage));
        let mut bytes = Vec::new();
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|cause| unavailable(url, cause))?;
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_PICTURE_BYTES {
                return Err(too_large());
            }
        }
        let format = format_of(&bytes).ok_or_else(|| unavailable(url, "not a picture"))?;
        Ok(LichessPicture {
            format,
            base64: STANDARD.encode(bytes),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::LICHESS_PICTURE_HOSTS;
    use crate::sources::{EVERY_SOURCE, host_of};

    #[test]
    fn every_picture_host_is_a_listed_source() {
        for host in LICHESS_PICTURE_HOSTS {
            assert!(
                EVERY_SOURCE
                    .iter()
                    .flat_map(|sources| sources.iter())
                    .any(|source| host_of(source.url) == host),
                "{host} is not in the core's sources"
            );
        }
    }
}
