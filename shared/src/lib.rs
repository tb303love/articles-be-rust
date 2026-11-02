//! Tipovi koji putuju između servera i aplikacije za telefon.
//! Promena polja ovde odmah pokaže (greškom kompajlera) gde se server i telefon više ne slažu.

pub mod scan;

pub use scan::{BarcodeRequest, StockReceiptRequest, StockReceiptResponse};
// Da telefon ne mora posebno da zavisi od `chrono`-a samo zbog roka trajanja
pub use chrono::NaiveDate;
