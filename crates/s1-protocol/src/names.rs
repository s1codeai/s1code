use std::borrow::Cow;
use std::fmt;

use serde::de::{DeserializeOwned, IntoDeserializer};
use serde::ser::{Impossible, Serialize, SerializeStruct, Serializer};

pub fn unit_name<T: Serialize>(value: &T) -> &'static str {
    match value.serialize(NameOf) {
        Ok(Cow::Borrowed(name)) => name,
        _ => panic!("{} is not a unit enum variant", std::any::type_name::<T>()),
    }
}

pub fn tag_name<T: Serialize>(value: &T) -> String {
    match value.serialize(NameOf) {
        Ok(name) => name.into_owned(),
        Err(_) => panic!(
            "{} is not an internally tagged enum",
            std::any::type_name::<T>()
        ),
    }
}

pub fn from_unit_name<T: DeserializeOwned>(name: &str) -> Option<T> {
    let deserializer: serde::de::value::StrDeserializer<'_, serde::de::value::Error> =
        name.into_deserializer();
    T::deserialize(deserializer).ok()
}

#[derive(Debug)]
struct Unnamed;

impl fmt::Display for Unnamed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("value has no wire name")
    }
}

impl std::error::Error for Unnamed {}

impl serde::ser::Error for Unnamed {
    fn custom<M: fmt::Display>(_: M) -> Self {
        Unnamed
    }
}

struct NameOf;

struct TagField(Option<Cow<'static, str>>);

impl SerializeStruct for TagField {
    type Ok = Cow<'static, str>;
    type Error = Unnamed;

    fn serialize_field<V: Serialize + ?Sized>(
        &mut self,
        _key: &'static str,
        value: &V,
    ) -> Result<(), Unnamed> {
        if self.0.is_none() {
            self.0 = Some(value.serialize(NameOf)?);
        }
        Ok(())
    }

    fn end(self) -> Result<Cow<'static, str>, Unnamed> {
        self.0.ok_or(Unnamed)
    }
}

macro_rules! unnamed {
    ($($method:ident($($arg:ty),*);)*) => {
        $(fn $method(self, $(_: $arg),*) -> Result<Cow<'static, str>, Unnamed> {
            Err(Unnamed)
        })*
    };
}

impl Serializer for NameOf {
    type Ok = Cow<'static, str>;
    type Error = Unnamed;
    type SerializeSeq = Impossible<Self::Ok, Unnamed>;
    type SerializeTuple = Impossible<Self::Ok, Unnamed>;
    type SerializeTupleStruct = Impossible<Self::Ok, Unnamed>;
    type SerializeTupleVariant = Impossible<Self::Ok, Unnamed>;
    type SerializeMap = Impossible<Self::Ok, Unnamed>;
    type SerializeStruct = TagField;
    type SerializeStructVariant = Impossible<Self::Ok, Unnamed>;

    unnamed! {
        serialize_bool(bool);
        serialize_i8(i8);
        serialize_i16(i16);
        serialize_i32(i32);
        serialize_i64(i64);
        serialize_u8(u8);
        serialize_u16(u16);
        serialize_u32(u32);
        serialize_u64(u64);
        serialize_f32(f32);
        serialize_f64(f64);
        serialize_char(char);
        serialize_bytes(&[u8]);
        serialize_none();
        serialize_unit();
        serialize_unit_struct(&'static str);
    }

    fn serialize_str(self, value: &str) -> Result<Cow<'static, str>, Unnamed> {
        Ok(Cow::Owned(value.to_owned()))
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Cow<'static, str>, Unnamed> {
        Ok(Cow::Borrowed(variant))
    }

    fn serialize_some<V: Serialize + ?Sized>(self, _: &V) -> Result<Self::Ok, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_newtype_struct<V: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: &V,
    ) -> Result<Self::Ok, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_newtype_variant<V: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &V,
    ) -> Result<Self::Ok, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Unnamed> {
        Err(Unnamed)
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeStruct, Unnamed> {
        Ok(TagField(None))
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Unnamed> {
        Err(Unnamed)
    }
}

#[cfg(test)]
mod tests {
    use serde::de::DeserializeOwned;

    use super::*;
    use crate::ErrorCode;
    use crate::checkpoint::{CheckpointStatus, RollbackFailure};
    use crate::event::{PermissionOutcome, StopReason, TurnTrigger};
    use crate::item::ActionCode;
    use crate::model::{AgentKind, AgentStatus, ThreadStatus};
    use crate::permission::PermissionMode;
    use crate::settings::FollowUp;

    macro_rules! every {
        ($ty:ident: $($variant:ident),+ $(,)?) => {{
            let exhaustive = |value: $ty| match value {
                $($ty::$variant)|+ => (),
            };
            let all = [$($ty::$variant),+];
            all.iter().copied().for_each(exhaustive);
            all
        }};
    }

    fn round_trip<T>(values: &[T], as_str: fn(T) -> &'static str)
    where
        T: Serialize + DeserializeOwned + Copy + PartialEq + std::fmt::Debug,
    {
        for value in values.iter().copied() {
            let name = as_str(value);
            assert_eq!(serde_json::to_value(value).unwrap(), name);
            assert_eq!(unit_name(&value), name);
            assert_eq!(from_unit_name::<T>(name), Some(value));
        }
        assert_eq!(from_unit_name::<T>("bogus"), None);
    }

    #[test]
    fn string_forms_match_serde_names() {
        round_trip(
            &every!(ThreadStatus: Idle, Running, WaitingApproval, Completed, Failed, Cancelled, Interrupted),
            ThreadStatus::as_str,
        );
        round_trip(
            &every!(PermissionMode: ApprovalRequired, AutoAcceptEdits, Auto, FullAccess),
            PermissionMode::as_str,
        );
        round_trip(
            &every!(ActionCode: Read, Search, List, Edit, Create, Delete, Move, Execute, Delegate, Fetch, Call),
            ActionCode::as_str,
        );
        round_trip(
            &every!(ErrorCode: ProtocolMismatch, HandshakeRequired, UnknownOp, InvalidParams, NotFound, AlreadyExists, ThreadBusy, CheckoutBusy, WorktreeUnavailable, WorktreeFetchFailed, WorktreeCreateFailed, WorktreeNoCommits, AlreadyResolved, PermissionExpired, AgentNotFound, AgentDisabled, AgentStartFailed, AgentAuthRequired, NotARepository, Disconnected, RollbackFailed, ContextTransferPending, HasRunningChildren, ChildStopFailed, Internal),
            ErrorCode::as_str,
        );
        round_trip(
            &every!(StopReason: EndTurn, MaxTokens, MaxTurnRequests, Refusal, Cancelled, Failed),
            StopReason::as_str,
        );
        round_trip(&every!(TurnTrigger: User), TurnTrigger::as_str);
        round_trip(
            &every!(PermissionOutcome: ApprovedOnce, ApprovedSession, Denied, Expired, Cancelled),
            PermissionOutcome::as_str,
        );
        round_trip(&every!(FollowUp: Queue, Steer), FollowUp::as_str);
        round_trip(
            &every!(CheckpointStatus: Ready, Missing, Error),
            CheckpointStatus::as_str,
        );
        round_trip(
            &every!(RollbackFailure: RollbackTargetInvalid, ActiveProviderChanged, ProviderTurnUnavailable, SharedWorkspace, UnexpectedFailure),
            RollbackFailure::as_str,
        );
        assert_eq!(
            RollbackFailure::SharedWorkspace.as_str(),
            "shared-workspace"
        );
        round_trip(
            &every!(AgentKind: Acp, Agy, Claude, Codex, Dsh, Fake, Opencode, Pi),
            AgentKind::as_str,
        );
        round_trip(
            &every!(AgentStatus: Checking, Disabled, NotInstalled, Unauthenticated, Ready),
            AgentStatus::as_str,
        );
        assert_eq!(PermissionMode::FullAccess.as_str(), "full-access");
        assert_eq!(
            ThreadStatus::parse("waiting_approval"),
            Some(ThreadStatus::WaitingApproval)
        );
    }
}
