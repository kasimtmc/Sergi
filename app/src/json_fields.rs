//! A JSON member's value as the kind it should be (none for another kind): strings only as strings, numbers only as
//! numbers, booleans only as booleans.

use kompoz::prelude::JsonElement;

/// A string's text.
pub fn string(v: Option<&JsonElement>) -> Option<&str> {
    v?.as_primitive().filter(|p| p.is_string()).map(|p| p.as_str())
}

/// A whole number at least 0.
pub fn unsigned(v: Option<&JsonElement>) -> Option<u64> {
    signed(v).and_then(|n| u64::try_from(n).ok())
}

/// A whole number.
pub fn signed(v: Option<&JsonElement>) -> Option<i64> {
    v?.as_primitive().filter(|p| !p.is_string())?.long_or_null()
}

/// A boolean.
pub fn flag(v: Option<&JsonElement>) -> Option<bool> {
    v?.as_primitive().filter(|p| !p.is_string())?.boolean_or_null()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kompoz::prelude::Json;

    #[test]
    fn each_kind_is_read_only_as_itself() {
        let v = Json.parse_to_json_element(r#"{"s":"12","n":12,"neg":-3,"f":1.5,"b":true,"bs":"true","z":null}"#);
        assert_eq!(string(v.get("s")), Some("12"));
        assert_eq!(string(v.get("n")), None);
        assert_eq!(string(v.get("z")), None);
        assert_eq!(unsigned(v.get("n")), Some(12));
        assert_eq!(unsigned(v.get("s")), None);
        assert_eq!(unsigned(v.get("neg")), None);
        assert_eq!(signed(v.get("neg")), Some(-3));
        assert_eq!(signed(v.get("f")), None);
        assert_eq!(flag(v.get("b")), Some(true));
        assert_eq!(flag(v.get("bs")), None);
        assert_eq!(flag(v.get("missing")), None);
    }
}
