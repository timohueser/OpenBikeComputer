use obc_ports::SettingsStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FakeSettings {
    brightness: u8,
}

#[derive(Default)]
struct FakeSettingsStore(Option<FakeSettings>);

impl SettingsStore for FakeSettingsStore {
    type Value = FakeSettings;

    fn load(&mut self) -> Option<Self::Value> {
        self.0
    }

    fn save(&mut self, value: &Self::Value) -> Result<(), obc_ports::SettingsSaveError> {
        self.0 = Some(*value);
        Ok(())
    }
}

#[test]
fn independent_fake_implements_settings_port() {
    let mut store = FakeSettingsStore::default();
    assert_eq!(store.load(), None);

    let settings = FakeSettings { brightness: 73 };
    store.save(&settings).expect("the in-memory fake's save is infallible");
    assert_eq!(store.load(), Some(settings));
}
