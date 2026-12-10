//! The entities easy-rustic announces via MQTT Discovery, and their states.

use serde_json::{Value, json};

use super::{Facts, Reason};
use crate::{
    config::{APP, HA_KEY},
    i18n::Tr,
};

pub struct Entity {
    /// Suffix of the entity id: `sensor.<HA_KEY>_<id>`.
    pub id: &'static str,
    pub component: &'static str,
    pub name: fn(&Tr) -> &'static str,
    /// Extra discovery fields.
    config: fn() -> Value,
}

pub const ENTITIES: &[Entity] = &[
    Entity {
        id: "status",
        component: "sensor",
        name: |t| t.ent_status,
        config: || {
            json!({"device_class": "enum", "options": ["ok", "running", "error"],
                   "state_topic": topic("status"), "icon": "mdi:cloud-check"})
        },
    },
    Entity {
        id: "problem",
        component: "binary_sensor",
        name: |t| t.ent_problem,
        config: || {
            json!({"device_class": "problem", "state_topic": topic("problem"),
                   "json_attributes_topic": topic("problem/attributes")})
        },
    },
    Entity {
        id: "letztes_backup",
        component: "sensor",
        name: |t| t.ent_last_backup,
        config: || json!({"device_class": "timestamp", "state_topic": topic("last_backup")}),
    },
    Entity {
        id: "speicher_belegt",
        component: "sensor",
        name: |t| t.storage_used,
        config: || {
            json!({"unit_of_measurement": "%", "state_class": "measurement",
                   "state_topic": topic("storage"), "icon": "mdi:database",
                   "json_attributes_topic": topic("storage/attributes")})
        },
    },
    Entity {
        id: "fortschritt",
        component: "sensor",
        name: |t| t.progress,
        config: || {
            json!({"unit_of_measurement": "%", "state_topic": topic("progress"),
                   "icon": "mdi:progress-upload"})
        },
    },
    Entity {
        id: "restore_test",
        component: "sensor",
        name: |t| t.m_restore_test,
        config: || {
            json!({"device_class": "enum", "options": ["passed", "failed", "never"],
                   "state_topic": topic("restore_test"), "icon": "mdi:backup-restore",
                   "json_attributes_topic": topic("restore_test/attributes")})
        },
    },
    Entity {
        id: "backup_starten",
        component: "button",
        name: |t| t.ent_backup_button,
        config: || {
            json!({"command_topic": command_topic(), "payload_press": "PRESS",
                   "icon": "mdi:play"})
        },
    },
    Entity {
        id: "ransomware_verdacht",
        component: "binary_sensor",
        name: |t| t.ent_suspicious,
        config: || json!({"device_class": "problem", "state_topic": topic("suspicious_backup")}),
    },
    Entity {
        id: "kontingent_zu_klein",
        component: "binary_sensor",
        name: |t| t.ent_quota,
        config: || json!({"device_class": "problem", "state_topic": topic("quota_too_small")}),
    },
];

pub fn topic(name: &str) -> String {
    format!("{HA_KEY}/{name}")
}

pub fn availability_topic() -> String {
    topic("availability")
}

pub fn command_topic() -> String {
    topic("backup/set")
}

fn node_id() -> String {
    APP.replace('-', "_")
}

impl Entity {
    pub fn entity_id(&self) -> String {
        format!("{}.{HA_KEY}_{}", self.component, self.id)
    }

    pub fn discovery_topic(&self, prefix: &str) -> String {
        format!(
            "{prefix}/{}/{}/{}/config",
            self.component,
            node_id(),
            self.id
        )
    }

    pub fn discovery(&self, configuration_url: Option<&str>, t: &Tr) -> Value {
        let mut device = json!({
            "identifiers": [node_id()],
            "name": APP,
            "manufacturer": APP,
            "model": (t.ent_model)(crate::engine::RUSTIC_VERSION),
            "sw_version": env!("CARGO_PKG_VERSION"),
        });
        if let Some(url) = configuration_url {
            device["configuration_url"] = json!(url);
        }
        let mut c = (self.config)();
        let m = c.as_object_mut().expect("entity config is an object");
        m.insert("name".into(), json!((self.name)(t)));
        m.insert(
            "unique_id".into(),
            json!(format!("{}_{}", node_id(), self.id)),
        );
        m.insert("default_entity_id".into(), json!(self.entity_id()));
        m.insert("availability_topic".into(), json!(availability_topic()));
        m.insert("has_entity_name".into(), json!(true));
        m.insert("device".into(), device);
        c
    }
}

/// Retained state messages: (topic, payload).
pub fn states(f: &Facts, reasons: &[Reason]) -> Vec<(String, String)> {
    let none = || "None".to_string();
    let on_off = |b: bool| if b { "ON" } else { "OFF" }.to_string();
    let iso = |t: i64| {
        chrono::DateTime::from_timestamp(t, 0)
            .map(|d| d.to_rfc3339())
            .unwrap_or_else(none)
    };
    vec![
        (topic("status"), f.status().into()),
        (topic("problem"), on_off(!reasons.is_empty())),
        (
            topic("problem/attributes"),
            json!({
                "reasons": reasons.iter().map(|r| r.code).collect::<Vec<_>>(),
                "messages": reasons.iter().map(|r| r.text.clone()).collect::<Vec<_>>(),
            })
            .to_string(),
        ),
        (topic("last_backup"), f.last_ok_at.map_or_else(none, iso)),
        (
            topic("storage"),
            f.storage_pct().map_or_else(none, |p| p.to_string()),
        ),
        (
            topic("storage/attributes"),
            json!({"stored_bytes": f.stored_bytes, "quota_bytes": f.quota_bytes,
            "last_rollover": f.last_rollover.as_ref().map(|r| json!({
                "at": iso(r.at), "removed": r.removed, "freed_bytes": r.freed_bytes,
            }))})
            .to_string(),
        ),
        (topic("progress"), progress_payload(f)),
        (
            topic("restore_test"),
            match f.restore_test {
                Some((true, _)) => "passed",
                Some((false, _)) => "failed",
                None => "never",
            }
            .into(),
        ),
        (
            topic("restore_test/attributes"),
            json!({"tested_at": f.restore_test.map(|(_, at)| iso(at))}).to_string(),
        ),
        (topic("suspicious_backup"), on_off(f.rollover_blocked)),
        (topic("quota_too_small"), on_off(f.quota_too_small)),
    ]
}

pub fn progress_payload(f: &Facts) -> String {
    match (f.running, f.progress_pct) {
        (true, Some(p)) => p.to_string(),
        (true, None) => "0".into(),
        _ => "None".into(),
    }
}

/// Automation for the HA page: notify when the problem sensor turns on.
pub fn example_automation(t: &Tr) -> String {
    let problem = format!("binary_sensor.{HA_KEY}_problem");
    let [alias, replace, title] = t.ha_automation;
    format!(
        r#"alias: "{APP}: {alias}"
triggers:
  - trigger: state
    entity_id: {problem}
    to: "on"
actions:
  - action: notify.notify  # {replace}
    data:
      title: "{title}"
      message: >-
        {{{{ state_attr('{problem}', 'messages') | join(', ') }}}}
mode: single
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_has_ids_and_device() {
        let e = &ENTITIES[0];
        let d = e.discovery(Some("https://backup.example.com"), crate::i18n::t());
        assert_eq!(d["default_entity_id"], "sensor.rustic_status");
        assert_eq!(d["unique_id"], "easy_rustic_status");
        assert_eq!(d["availability_topic"], "rustic/availability");
        assert_eq!(
            d["device"]["configuration_url"],
            "https://backup.example.com"
        );
        assert_eq!(
            e.discovery_topic("homeassistant"),
            "homeassistant/sensor/easy_rustic/status/config"
        );
        let ids: Vec<String> = ENTITIES.iter().map(Entity::entity_id).collect();
        assert!(ids.contains(&"button.rustic_backup_starten".to_string()));
        assert!(ids.contains(&"binary_sensor.rustic_problem".to_string()));
    }

    #[test]
    fn states_reflect_facts() {
        let f = Facts {
            running: true,
            progress_pct: Some(42),
            stored_bytes: Some(231),
            quota_bytes: Some(500),
            last_ok_at: Some(0),
            ..Default::default()
        };
        let reasons = vec![Reason {
            code: "test",
            text: "Test".into(),
        }];
        let s: std::collections::HashMap<String, String> =
            states(&f, &reasons).into_iter().collect();
        assert_eq!(s["rustic/status"], "running");
        assert_eq!(s["rustic/problem"], "ON");
        assert_eq!(s["rustic/progress"], "42");
        assert_eq!(s["rustic/storage"], "46.2");
        assert_eq!(s["rustic/last_backup"], "1970-01-01T00:00:00+00:00");
        assert!(s["rustic/problem/attributes"].contains("\"test\""));
    }

    #[test]
    fn automation_mentions_problem_sensor() {
        let y = example_automation(crate::i18n::t());
        assert!(y.contains("entity_id: binary_sensor.rustic_problem"));
        assert!(y.contains("{{ state_attr('binary_sensor.rustic_problem', 'messages')"));
    }
}
