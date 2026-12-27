//! Compatibility checks for JDE's backport of RUSTSEC-2026-0724.
use zbus::{
    message::{Header, PrimaryHeader, Type},
    zvariant::{LE, Value, serialized::Context, to_bytes},
};

#[test]
fn extension_fields_do_not_hide_known_fields() {
    for code in [10u8, 42, 255] {
        let fields = vec![
            (2u8, Value::from("org.example.Service")),
            (code, Value::from(7u32)),
            (3u8, Value::from("Ping")),
        ];
        let value = (PrimaryHeader::new(Type::MethodCall, 0), fields);
        let data = to_bytes(Context::new_dbus(LE, 0), &value).unwrap();
        let (header, consumed) = data.deserialize::<Header<'_>>().unwrap();
        assert_eq!(consumed, data.len());
        assert_eq!(header.interface().unwrap().as_str(), "org.example.Service");
        assert_eq!(header.member().unwrap().as_str(), "Ping");
    }
}

#[test]
fn extension_bits_do_not_clear_known_flags() {
    for flags in 0..=u8::MAX {
        let value = (b'l', 1u8, flags, 1u8, 0u32, 1u32);
        let data = to_bytes(Context::new_dbus(LE, 0), &value).unwrap();
        let (primary, _) = data.deserialize::<PrimaryHeader>().unwrap();
        assert_eq!(primary.flags().bits(), flags & 0x07);
    }
}

#[test]
fn reserved_zero_and_invalid_known_values_stay_invalid() {
    for field in [(0u8, Value::from("Reserved")), (3u8, Value::from(1u32))] {
        let value = (PrimaryHeader::new(Type::MethodCall, 0), vec![field]);
        let data = to_bytes(Context::new_dbus(LE, 0), &value).unwrap();
        assert!(data.deserialize::<Header<'_>>().is_err());
    }
}
