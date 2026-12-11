//! Decimal JSON representation preserves all 63 positive bits on the Web.
use serde::{Deserialize, Deserializer, Serializer};

fn parse<E: serde::de::Error>(value: String) -> Result<i64, E> {
    let id = value.parse::<i64>().map_err(E::custom)?;
    if id <= 0 || id.to_string() != value {
        return Err(E::custom("expected a canonical positive decimal ID"));
    }
    Ok(id)
}

pub fn serialize<S: Serializer>(id: &i64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(id)
}

pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    parse(String::deserialize(d)?)
}

pub mod list {
    use super::*;
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<i64>, D::Error> {
        Vec::<String>::deserialize(d)?.into_iter().map(parse).collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_legacy_and_noncanonical_wire_ids() {
        for id in ["0", "-1", "01", "9223372036854775808", "550e8400-e29b-41d4-a716-446655440000"] {
            assert!(super::parse::<serde::de::value::Error>(id.into()).is_err());
        }
        assert_eq!(
            super::parse::<serde::de::value::Error>("9223372036854775807".into()).unwrap(),
            i64::MAX
        );
    }
}
