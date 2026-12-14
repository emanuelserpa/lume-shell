use crate::types::{AuthRequestKind, ErrorCode, ManagedObjects, PropertyMap};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum DbusVal {
    Str(String),
    ObjectPath(String),
    Bool(bool),
    Byte(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Bytes(Vec<u8>),
    Array(Vec<DbusVal>),
    Dict(BTreeMap<String, DbusVal>),
    Other,
}

impl DbusVal {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) | Self::ObjectPath(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u8(&self) -> Option<u8> {
        match self {
            Self::Byte(v) => Some(*v),
            Self::U16(v) => u8::try_from(*v).ok(),
            Self::U32(v) => u8::try_from(*v).ok(),
            Self::I32(v) if *v >= 0 => u8::try_from(*v).ok(),
            _ => None,
        }
    }

    pub fn as_i16(&self) -> Option<i16> {
        match self {
            Self::I16(v) => Some(*v),
            Self::I32(v) => i16::try_from(*v).ok(),
            Self::Byte(v) => Some(*v as i16),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::U32(v) => Some(*v),
            Self::Byte(v) => Some(*v as u32),
            Self::U16(v) => Some(*v as u32),
            Self::I32(v) if *v >= 0 => Some(*v as u32),
            Self::U64(v) => u32::try_from(*v).ok(),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::U64(v) => Some(*v),
            Self::U32(v) => Some(*v as u64),
            Self::Byte(v) => Some(*v as u64),
            Self::I64(v) if *v >= 0 => Some(*v as u64),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(b) => Some(b.as_slice()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[DbusVal]> {
        match self {
            Self::Array(arr) => Some(arr.as_slice()),
            _ => None,
        }
    }

    pub fn as_dict(&self) -> Option<&BTreeMap<String, DbusVal>> {
        match self {
            Self::Dict(map) => Some(map),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DbusArg {
    ObjectPath(String),
    Str(String),
    Bool(bool),
    U32(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError {
    pub dbus_name: String,
    pub message: String,
}

impl TransportError {
    pub fn new(dbus_name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            dbus_name: dbus_name.into(),
            message: message.into(),
        }
    }

    pub fn to_error_code(&self) -> ErrorCode {
        let name = self.dbus_name.as_str();
        let msg = self.message.to_ascii_lowercase();
        if name == "org.freedesktop.DBus.Error.ServiceUnknown"
            || name == "org.freedesktop.DBus.Error.NameHasNoOwner"
            || name == "org.freedesktop.DBus.Error.Disconnected"
            || msg.contains("serviceunknown")
        {
            return ErrorCode::BluezUnavailable;
        }
        if name == "org.bluez.Error.NotReady" {
            return ErrorCode::AdapterOff;
        }
        if name == "org.bluez.Error.DoesNotExist"
            || name == "org.freedesktop.DBus.Error.UnknownObject"
        {
            return ErrorCode::DeviceNotFound;
        }
        if name == "org.bluez.Error.AuthenticationCanceled" {
            return ErrorCode::AuthCanceled;
        }
        if name == "org.bluez.Error.AuthenticationTimeout"
            || name == "org.freedesktop.DBus.Error.NoReply"
        {
            return ErrorCode::AuthTimeout;
        }
        if name == "org.bluez.Error.AuthenticationFailed"
            || name == "org.bluez.Error.AuthenticationRejected"
            || name == "org.bluez.Error.Rejected"
        {
            return ErrorCode::AuthRejected;
        }
        if name == "org.bluez.Error.InProgress" || name == "org.bluez.Error.AlreadyExists" {
            return ErrorCode::OperationInFlight;
        }
        if name == "org.bluez.Error.NotAuthorized"
            || name == "org.freedesktop.DBus.Error.AccessDenied"
            || name == "org.bluez.Error.NotPermitted"
        {
            return ErrorCode::PermissionDenied;
        }
        if name == "org.bluez.Error.NotSupported" || name == "org.bluez.Error.NotAvailable" {
            return ErrorCode::Unsupported;
        }
        if name == "org.bluez.Error.InvalidArguments" {
            return ErrorCode::InvalidInput;
        }
        ErrorCode::ConnectionFailed
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BusEvent {
    InterfacesAdded {
        object_path: String,
        interfaces: BTreeMap<String, PropertyMap>,
    },
    InterfacesRemoved {
        object_path: String,
        interfaces: Vec<String>,
    },
    PropertiesChanged {
        object_path: String,
        interface: String,
        changed: PropertyMap,
        invalidated: Vec<String>,
    },
    BluezOwnerChanged {
        has_owner: bool,
    },
    AgentCall {
        call_id: u64,
        device_path: String,
        auth: AuthRequestKind,
    },
    MethodFailed {
        object_path: String,
        method: String,
        error: TransportError,
    },
    AgentCancel,
    AgentRelease,
    ResyncRequired,
}

#[derive(Clone, PartialEq, Eq)]
pub enum AgentMethodReply {
    Void,
    PinCode(String),
    Passkey(u32),
}

impl std::fmt::Debug for AgentMethodReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Void => write!(f, "Void"),
            Self::PinCode(_) => write!(f, "PinCode([REDACTED])"),
            Self::Passkey(_) => write!(f, "Passkey([REDACTED])"),
        }
    }
}

pub trait BluezTransport {
    fn get_managed_objects(&mut self) -> Result<ManagedObjects, TransportError>;
    fn call_method(
        &mut self,
        object_path: &str,
        interface: &str,
        method: &str,
        args: &[DbusArg],
        timeout_ms: i32,
    ) -> Result<(), TransportError>;
    fn set_property(
        &mut self,
        object_path: &str,
        interface: &str,
        property: &str,
        value: DbusArg,
        timeout_ms: i32,
    ) -> Result<(), TransportError>;
    fn register_agent(&mut self, agent_path: &str, capability: &str) -> Result<(), TransportError>;
    fn unregister_agent(&mut self, agent_path: &str) -> Result<(), TransportError>;
    fn request_default_agent(&mut self, agent_path: &str) -> Result<(), TransportError>;
    fn poll_events(&mut self, wait_ms: i32) -> Result<Vec<BusEvent>, TransportError>;
    fn reply_agent_call(
        &mut self,
        call_id: u64,
        reply: Result<AgentMethodReply, ErrorCode>,
    ) -> Result<(), TransportError>;
}
