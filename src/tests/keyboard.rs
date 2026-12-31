use device_core::Connection;
use device_core::keyboard::{
    Actuation,
    KeyActuation,
    KeyboardSnapshot,
    KeyboardState,
    Light,
    Lighting,
    Limits,
    MacroSlot,
    Params,
    Rollover,
};

pub fn snapshot() -> KeyboardSnapshot {
    let light = Light {
        mode: 3,
        mode_name: Some("单色常亮".into()),
        brightness_percent: 80,
        speed_raw: 50,
        speed_percent: 50,
        colorful: false,
        rgb: [255, 79, 0],
    };
    let keys = vendor_atk::layout::KEYS.iter().map(|k| {
        let key = KeyActuation {
            travel_um: 1500,
            rt:        k.name == "W",
            down_um:   150,
            up_um:     150,
        };
        (k.name.into(), key)
    });
    KeyboardSnapshot {
        generation: 3,
        connection: Connection::Online,
        firmware: Some("2.12".into()),
        data: Some(KeyboardState {
            active_slot: 1,
            params:      Params {
                win_lock:      false,
                anti_mistouch: true,
                ai_match:      false,
                nkro:          Rollover::Auto,
                nkro_active:   true,
                polling_hz:    8000,
                sleep_minutes: None,
            },
            actuation:   Actuation {
                top_deadzone_um: 160,
                bottom_deadzone_um: 160,
                travel: Limits {
                    min_um:  100,
                    max_um:  3200,
                    step_um: 5,
                },
                rt: Limits {
                    min_um:  10,
                    max_um:  3200,
                    step_um: 5,
                },
                keys: keys.collect(),
            },
            lighting:    Lighting {
                backlight: Light {
                    mode: 2,
                    speed_raw: 127,
                    ..light.clone()
                },
                logo:      light.clone(),
                ambient:   vendor_atk::lighting::AMBIENT
                    .into_iter()
                    .map(|name| (name.into(), light.clone()))
                    .collect(),
                custom:    Default::default(),
            },
            base:        Default::default(),
            function:    Default::default(),
            macros:      (1..=8)
                .map(|slot| MacroSlot {
                    slot,
                    mode: None,
                    count: None,
                    steps: vec![],
                })
                .collect(),
        }),
        ..Default::default()
    }
}
