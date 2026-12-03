//! The Settings tree. The hub and its pages are one screen type over row tables
//! ([`page`]); the editors of their values are the drawer's own editor, opened as a sheet over
//! the page. The screens with a shape of their own — the Fields grid, the Language pick list, the
//! Sensors lists, the Firmware page, the About credits and the Reset confirm — keep their own
//! files.

mod about;
mod add_field;
/// The bike sprites for the ride-start card that has no route.
pub(crate) mod bike_icons;
mod clock;
mod fields;
mod firmware;
mod language;
pub(crate) mod page;
mod reset;
mod sensors;

pub use about::AboutScreen;
pub use add_field::AddFieldScreen;
pub use fields::StatFieldsScreen;
pub use firmware::FirmwareScreen;
pub use language::LanguageScreen;
pub use page::SettingsPage;
pub use reset::ResetScreen;
pub(crate) use sensors::{kind_msg, status_line, wake_msg};
pub use sensors::{SensorScanScreen, SensorsScreen};
