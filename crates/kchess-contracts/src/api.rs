use std::future::Future;
use std::pin::Pin;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::core_api::{CoreApi, METHODS};
use crate::error::{CoreError, ErrorKind};
use crate::types::{Assistance, ProfileArea};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

pub trait CoreCall: Send + Sized + 'static {
    const METHOD: &'static str;
    type Answer: DeserializeOwned + Send + 'static;
    const READS: &'static [ProfileArea] = &[];
    type Made: CoreCall<Answer = Self::Answer>;
    fn made(self) -> Result<Self::Made, CoreError>;
    fn args(self) -> Result<Vec<Value>, CoreError>;
    fn checked(&self) -> Result<Vec<Value>, CoreError>;
    fn run<A: CoreApi>(
        self,
        api: &A,
    ) -> impl Future<Output = Result<Self::Answer, CoreError>> + Send;
}

impl<C: CoreCall> CoreCall for Result<C, CoreError> {
    const METHOD: &'static str = C::METHOD;
    type Answer = C::Answer;
    const READS: &'static [ProfileArea] = C::READS;
    type Made = C::Made;

    fn made(self) -> Result<Self::Made, CoreError> {
        self?.made()
    }

    fn args(self) -> Result<Vec<Value>, CoreError> {
        self?.args()
    }

    fn checked(&self) -> Result<Vec<Value>, CoreError> {
        self.as_ref().map_err(Clone::clone)?.checked()
    }

    fn run<A: CoreApi>(
        self,
        api: &A,
    ) -> impl Future<Output = Result<Self::Answer, CoreError>> + Send {
        let run = self.map(|call| call.run(api));
        async move { run?.await }
    }
}

pub fn build<C: CoreCall>(make: impl FnOnce() -> Result<C, CoreError>) -> Result<C, CoreError> {
    make()
}

pub fn decode<C: CoreCall>(answer: Value) -> Result<C::Answer, CoreError> {
    serde_json::from_value(answer).map_err(|cause| {
        CoreError::wrap(
            crate::said::the_cores_answer_to_could_not_be(C::METHOD.to_string()),
            cause,
        )
    })
}

pub(crate) fn without_trailing_nulls(mut args: Vec<Value>) -> Vec<Value> {
    while args.last().is_some_and(Value::is_null) {
        args.pop();
    }
    args
}

pub fn arg(method: &str, value: impl Serialize) -> Result<Value, CoreError> {
    serde_json::to_value(value).map_err(|cause| unwritten(method, cause))
}

fn unwritten(method: &str, cause: impl std::fmt::Display) -> CoreError {
    CoreError::wrap(
        crate::said::an_argument_of_could_not_be_written(method.to_string()),
        cause,
    )
}

#[doc(hidden)]
pub(crate) fn checked_arg(method: &str, value: &impl Serialize) -> Result<Value, CoreError> {
    serde_json::to_value(value).map_err(|cause| unwritten(method, cause))
}

pub struct Param {
    pub name: &'static str,
    pub optional: bool,
    pub ty: &'static str,
}

pub struct Method {
    pub name: &'static str,
    pub doc: &'static str,
    pub params: &'static [Param],
    pub assist: Option<Assist>,
    pub writes: &'static [ProfileArea],
    pub reads: &'static [ProfileArea],
    pub answer: &'static str,
}

pub fn method(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|method| method.name == name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assist {
    Engine,
    Analysis,
    Review,
    Lookups,
    Explain,
}

impl Assist {
    pub fn refused(self, why: Assistance) -> CoreError {
        CoreError::new(self.refusal(why)).with_kind(ErrorKind::Withheld)
    }

    pub(crate) fn refusal(self, why: Assistance) -> crate::said::Said {
        match (self, why) {
            (Assist::Engine, Assistance::Unverified) => {
                crate::said::ENGINE_ASSISTANCE_IS_UNAVAILABLE_UNTIL_YOUR_LICHESS
            }
            (Assist::Engine, Assistance::Arena) => {
                crate::said::ENGINE_ASSISTANCE_IS_UNAVAILABLE_WHILE_YOU_PLAY
            }
            (Assist::Engine, _) => crate::said::ENGINE_ASSISTANCE_IS_UNAVAILABLE_DURING_A_LIVE,
            (Assist::Analysis, Assistance::Unverified) => {
                crate::said::ANALYSIS_IS_UNAVAILABLE_UNTIL_YOUR_LICHESS_GAME
            }
            (Assist::Analysis, Assistance::Arena) => {
                crate::said::ANALYSIS_IS_UNAVAILABLE_WHILE_YOU_PLAY_IN
            }
            (Assist::Analysis, _) => crate::said::ANALYSIS_IS_UNAVAILABLE_DURING_A_LIVE_LICHESS,
            (Assist::Review, Assistance::Unverified) => {
                crate::said::REVIEW_IS_UNAVAILABLE_UNTIL_YOUR_LICHESS_GAME
            }
            (Assist::Review, Assistance::Arena) => {
                crate::said::REVIEW_IS_UNAVAILABLE_WHILE_YOU_PLAY_IN
            }
            (Assist::Review, _) => crate::said::REVIEW_IS_UNAVAILABLE_DURING_A_LIVE_LICHESS,
            (Assist::Lookups, Assistance::Unverified) => {
                crate::said::POSITION_LOOKUPS_ARE_UNAVAILABLE_UNTIL_YOUR_LICHESS
            }
            (Assist::Lookups, Assistance::Arena) => {
                crate::said::POSITION_LOOKUPS_ARE_UNAVAILABLE_WHILE_YOU_PLAY
            }
            (Assist::Lookups, _) => crate::said::POSITION_LOOKUPS_ARE_UNAVAILABLE_DURING_A_LIVE,
            (Assist::Explain, Assistance::Unverified) => {
                crate::said::EXPLANATIONS_ARE_UNAVAILABLE_UNTIL_YOUR_LICHESS_GAME
            }
            (Assist::Explain, Assistance::Arena) => {
                crate::said::EXPLANATIONS_ARE_UNAVAILABLE_WHILE_YOU_PLAY_IN
            }
            (Assist::Explain, _) => crate::said::EXPLANATIONS_ARE_UNAVAILABLE_DURING_A_LIVE_LICHESS,
        }
    }
}

#[doc(hidden)]
pub(crate) fn count_error(method: &str) -> crate::said::Said {
    crate::said::check_invalid_argument_count(method)
}

#[doc(hidden)]
pub(crate) fn typed<T: DeserializeOwned>(
    args: &[Value],
    at: usize,
) -> Result<T, crate::said::Said> {
    crate::check::check(args.get(at).cloned().unwrap_or(Value::Null))
}

#[doc(hidden)]
pub(crate) fn listed(value: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|cause| cause.to_string())
}

#[doc(hidden)]
pub(crate) fn answer(value: impl Serialize) -> Result<Value, CoreError> {
    serde_json::to_value(value)
        .map_err(|cause| CoreError::wrap(crate::said::COULD_NOT_SEND_THE_ANSWER, cause))
}

macro_rules! core_api {
    (@assist) => { None };
    (@assist $gate:ident) => { Some(Assist::$gate) };
    (@count) => { 0usize };
    (@count $head:ident $($tail:ident)*) => { 1usize + core_api!(@count $($tail)*) };
    ($(
        $(#[doc = $area_doc:literal])*
        trait $area:ident {
            $(
                $(#[doc = $doc:literal])*
                $(#[assist($gate:ident)])?
                $(#[writes($($written:ident),*)])?
                $(#[reads($($read:ident),*)])?
                $(#[check($together:path)])?
                $call:ident = $method:literal fn $fn:ident(
                    $($arg:ident : $ty:ty),*
                    $(; $($opt:ident : $opt_ty:ty),+)?
                ) -> $answer:ty;
            )*
        }
    )*) => {
        pub mod calls {
            use serde_json::Value;
            #[allow(unused_imports)]
            use crate::types::*;
            #[allow(unused_imports)]
            use crate::check::*;

            pub use crate::api::{CoreCall, arg, build, decode};

            $($(
                $(#[doc = $doc])*
                #[derive(Debug, Clone, PartialEq)]
                pub struct $call {
                    $(pub $arg: $ty,)*
                    $($(pub $opt: $opt_ty,)+)?
                }

                impl CoreCall for $call {
                    const METHOD: &'static str = $method;
                    type Answer = $answer;
                    const READS: &'static [ProfileArea] = &[$($(ProfileArea::$read),*)?];
                    type Made = Self;
                    fn made(self) -> Result<Self, crate::error::CoreError> {
                        Ok(self)
                    }
                    fn args(self) -> Result<Vec<Value>, crate::error::CoreError> {
                        Ok(crate::api::without_trailing_nulls(vec![
                            $(crate::api::arg($method, self.$arg)?,)*
                            $($(crate::api::arg($method, self.$opt)?,)+)?
                        ]))
                    }
                    fn checked(
                        &self,
                    ) -> Result<Vec<Value>, crate::error::CoreError> {
                        Ok(vec![
                            $(crate::api::checked_arg($method, &self.$arg)?,)*
                            $($(crate::api::checked_arg($method, &self.$opt)?,)+)?
                        ])
                    }
                    fn run<A: super::CoreApi>(
                        self,
                        api: &A,
                    ) -> impl ::std::future::Future<
                        Output = Result<$answer, crate::error::CoreError>,
                    > + Send {
                        let args = self.checked();
                        async move { super::runs::$fn(api, args?).await }
                    }
                }
            )*)*
        }

        mod arguments {
            #[allow(unused_imports)]
            use super::*;

            $($(
                #[allow(unused_assignments, unused_mut, unused_variables, clippy::unused_unit)]
                pub(super) fn $fn(
                    method: &str,
                    args: &[Value],
                ) -> Result<($($ty,)* $($($opt_ty,)+)?), crate::said::Said> {
                    let required = core_api!(@count $($arg)*);
                    let total = required $(+ core_api!(@count $($opt)+))?;
                    if args.len() < required || args.len() > total {
                        return Err(count_error(method));
                    }
                    let mut at = 0;
                    $(
                        let $arg: $ty = crate::api::typed::<$ty>(args, at)?;
                        at += 1;
                    )*
                    $($(
                        let $opt: $opt_ty = crate::api::typed::<$opt_ty>(args, at)?;
                        at += 1;
                    )+)?
                    let all = ($($arg,)* $($($opt,)+)?);
                    $($together(&all)?;)?
                    Ok(all)
                }
            )*)*
        }

        $(
            $(#[doc = $area_doc])*
            pub trait $area: Sync {
                $(
                    $(#[doc = $doc])*
                    fn $fn(
                        &self,
                        $($arg: $ty,)*
                        $($($opt: $opt_ty,)+)?
                    ) -> impl ::std::future::Future<Output = Result<$answer, CoreError>> + Send;
                )*
            }
        )*

        #[doc(hidden)]
        pub mod runs {
            #[allow(unused_imports)]
            use super::*;

            $($(
                pub async fn $fn<A: CoreApi>(api: &A, args: Vec<Value>) -> Result<$answer, CoreError> {
                    let checked = arguments::$fn($method, &args);
                    drop(args);
                    let ($($arg,)* $($($opt,)+)?) = match checked {
                        Ok(checked) => checked,
                        Err(cause) => {
                            api.refused_arguments($method, &cause.english());
                            return Err(CoreError::new(cause));
                        }
                    };
                    $(
                        let why = api.assistance();
                        if why != Assistance::Allowed {
                            return Err(Assist::$gate.refused(why));
                        }
                    )?
                    let answered = match Box::pin(api.$fn($($arg,)* $($($opt,)+)?)).await {
                        Ok(answered) => answered,
                        Err(cause) => {
                            api.failed($method, &cause);
                            return Err(cause);
                        }
                    };
                    $(
                        let why = api.assistance();
                        if why != Assistance::Allowed {
                            return Err(Assist::$gate.refused(why));
                        }
                    )?
                    $(api.changed(&[$(ProfileArea::$written),*]);)?
                    Ok(answered)
                }
            )*)*
        }

        pub trait CoreApi: $($area +)* Sync {
            fn assistance(&self) -> Assistance;
            fn refused_arguments(&self, method: &str, cause: &str);
            fn failed(&self, method: &str, cause: &CoreError);
            fn changed(&self, areas: &'static [ProfileArea]);
        }

        #[doc(hidden)]
        pub trait AnswerEveryMethod: Sync {
            fn answer_method(&self, method: &'static str) -> Result<Value, CoreError>;
        }

        $(
            #[allow(unused_variables)]
            impl<T: AnswerEveryMethod> $area for T {
                $(
                    fn $fn(
                        &self,
                        $($arg: $ty,)*
                        $($($opt: $opt_ty,)+)?
                    ) -> impl ::std::future::Future<Output = Result<$answer, CoreError>> + Send {
                        ::std::future::ready(self.answer_method($method).and_then(|answer| {
                            serde_json::from_value(answer).map_err(|cause| {
                                CoreError::caused_by(crate::said::invalid_answer_of($method.to_string()), cause)
                            })
                        }))
                    }
                )*
            }
        )*

        pub const METHODS: &[Method] = &[$($(
            Method {
                name: $method,
                doc: concat!($($doc, "\n",)*),
                params: &[
                    $(Param { name: stringify!($arg), optional: false, ty: stringify!($ty) },)*
                    $($(Param { name: stringify!($opt), optional: true, ty: stringify!($opt_ty) },)+)?
                ],
                assist: core_api!(@assist $($gate)?),
                writes: &[$($(ProfileArea::$written),*)?],
                reads: &[$($(ProfileArea::$read),*)?],
                answer: stringify!($answer),
            },
        )*)*];

        #[doc(hidden)]
        pub fn method_schemas(
            generator: &mut schemars::SchemaGenerator,
        ) -> Vec<crate::wire::MethodSchema> {
            vec![$($(
                crate::wire::MethodSchema {
                    name: $method,
                    params: vec![
                        $(crate::wire::ParamSchema {
                            name: stringify!($arg),
                            optional: false,
                            schema: generator.subschema_for::<$ty>(),
                        },)*
                        $($(crate::wire::ParamSchema {
                            name: stringify!($opt),
                            optional: true,
                            schema: generator.subschema_for::<$opt_ty>(),
                        },)+)?
                    ],
                    answer: generator.subschema_for::<$answer>(),
                },
            )*)*]
        }

        #[allow(unused_variables)]
        pub fn check_arguments(method: &str, args: Vec<Value>) -> Option<Result<Vec<Value>, String>> {
            Some(match method {
                $($(
                    $method => arguments::$fn(method, &args).map_err(|cause| cause.english()).and_then(
                        |($($arg,)* $($($opt,)+)?)| {
                            Ok(vec![
                                $(crate::api::listed(&$arg)?,)*
                                $($(crate::api::listed(&$opt)?,)+)?
                            ])
                        },
                    ),
                )*)*
                _ => return None,
            })
        }

        pub fn reread_answer(method: &str, answer: Value) -> Option<Result<Value, String>> {
            Some(match method {
                $($(
                    $method => serde_json::from_value::<$answer>(answer)
                        .map_err(|cause| cause.to_string())
                        .and_then(|read| {
                            serde_json::to_value(read).map_err(|cause| cause.to_string())
                        }),
                )*)*
                _ => return None,
            })
        }

        pub async fn dispatch<A: CoreApi>(
            api: &A,
            method: &str,
            args: Vec<Value>,
        ) -> Result<Value, CoreError> {
            match method {
                $($(
                    $method => answer(runs::$fn(api, args).await?),
                )*)*
                _ => Err(CoreError::new(crate::said::unknown_core_method(method.to_string()))),
            }
        }
    };
}

pub(crate) use core_api;
