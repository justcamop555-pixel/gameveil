//! The activity payload sent to Discord with `SET_ACTIVITY`.
//!
//! Field names and limits follow the Discord RPC documentation:
//! <https://discord.com/developers/docs/topics/rpc#setactivity>

use serde_json::{Map, Value, json};

/// A Rich Presence activity.
///
/// Every field is optional; only the fields that are set are serialised, which
/// is important because Discord rejects e.g. an empty `buttons` array.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// Override the application name (only honoured by clients such as Vencord).
    pub name: Option<String>,
    /// `0` Playing, `2` Listening, `3` Watching, `5` Competing.
    pub activity_type: Option<u8>,
    /// `0` Name, `1` State, `2` Details.
    pub status_display_type: Option<u8>,
    pub details: Option<String>,
    pub state: Option<String>,
    /// Unix time in milliseconds.
    pub start_timestamp: Option<i64>,
    /// Unix time in milliseconds.
    pub end_timestamp: Option<i64>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    /// Party id; serialised as `party.id`.
    pub party_id: Option<String>,
    /// `[current, max]`; serialised as `party.size`.
    pub party_size: Option<[i32; 2]>,
    /// Up to two `(label, url)` pairs.
    pub buttons: Option<Vec<(String, String)>>,
}

impl Activity {
    pub fn new() -> Self {
        Self::default()
    }

    /// Convert to the JSON object Discord expects. Returns `None` when the
    /// activity carries no information at all.
    pub fn to_json(&self) -> Option<Value> {
        let mut map = Map::new();

        if let Some(name) = &self.name {
            map.insert("name".into(), json!(name));
        }
        if let Some(kind) = self.activity_type {
            map.insert("type".into(), json!(kind));
        }
        if let Some(display) = self.status_display_type {
            map.insert("status_display_type".into(), json!(display));
        }
        if let Some(details) = &self.details {
            map.insert("details".into(), json!(details));
        }
        if let Some(state) = &self.state {
            map.insert("state".into(), json!(state));
        }

        let mut timestamps = Map::new();
        if let Some(start) = self.start_timestamp {
            timestamps.insert("start".into(), json!(start));
        }
        if let Some(end) = self.end_timestamp {
            timestamps.insert("end".into(), json!(end));
        }
        if !timestamps.is_empty() {
            map.insert("timestamps".into(), Value::Object(timestamps));
        }

        let mut assets = Map::new();
        for (image_key, text_key, image, text) in [
            (
                "large_image",
                "large_text",
                &self.large_image,
                &self.large_text,
            ),
            (
                "small_image",
                "small_text",
                &self.small_image,
                &self.small_text,
            ),
        ] {
            // Hover texts are only meaningful together with their image;
            // sending an orphan text just bloats the payload.
            let Some(image) = image.as_ref().filter(|v| !v.is_empty()) else {
                continue;
            };
            assets.insert(image_key.into(), json!(image));
            if let Some(text) = text.as_ref().filter(|v| !v.is_empty()) {
                assets.insert(text_key.into(), json!(text));
            }
        }
        if !assets.is_empty() {
            map.insert("assets".into(), Value::Object(assets));
        }

        let mut party = Map::new();
        if let Some(id) = self.party_id.as_ref().filter(|v| !v.is_empty()) {
            party.insert("id".into(), json!(id));
        }
        if let Some([current, max]) = self.party_size {
            party.insert("size".into(), json!([current, max]));
        }
        if !party.is_empty() {
            map.insert("party".into(), Value::Object(party));
        }

        if let Some(buttons) = &self.buttons {
            let buttons: Vec<Value> = buttons
                .iter()
                .take(2)
                .map(|(label, url)| json!({ "label": label, "url": url }))
                .collect();
            if !buttons.is_empty() {
                map.insert("buttons".into(), Value::Array(buttons));
            }
        }

        if map.is_empty() {
            None
        } else {
            Some(Value::Object(map))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_activity_has_no_json() {
        assert!(Activity::new().to_json().is_none());
    }

    #[test]
    fn serialises_nested_objects() {
        let activity = Activity {
            name: Some("Helldivers 2".into()),
            activity_type: Some(3),
            status_display_type: Some(1),
            details: Some("Terminid front".into()),
            state: Some("Super Helldive".into()),
            start_timestamp: Some(1000),
            end_timestamp: None,
            large_image: Some("https://example.com/a.png".into()),
            large_text: Some("Large".into()),
            small_image: None,
            small_text: Some("ignored without image".into()),
            party_id: Some("abc".into()),
            party_size: Some([2, 4]),
            buttons: Some(vec![
                ("One".into(), "https://one.example".into()),
                ("Two".into(), "https://two.example".into()),
                ("Three".into(), "https://three.example".into()),
            ]),
        };
        let json = activity.to_json().unwrap();
        assert_eq!(json["name"], "Helldivers 2");
        assert_eq!(json["type"], 3);
        assert_eq!(json["status_display_type"], 1);
        assert_eq!(json["timestamps"], json!({"start": 1000}));
        assert_eq!(
            json["assets"],
            json!({"large_image": "https://example.com/a.png", "large_text": "Large"})
        );
        assert_eq!(json["party"], json!({"id": "abc", "size": [2, 4]}));
        assert_eq!(json["buttons"].as_array().unwrap().len(), 2);
        assert!(json.get("secrets").is_none());
    }

    #[test]
    fn playing_and_name_display_are_omitted_as_defaults() {
        let activity = Activity {
            details: Some("hi".into()),
            activity_type: None,
            status_display_type: None,
            ..Activity::default()
        };
        let json = activity.to_json().unwrap();
        assert_eq!(json, json!({"details": "hi"}));
    }
}
