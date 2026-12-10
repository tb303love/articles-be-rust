//! Tipovi koji putuju između servera i aplikacije za telefon.
//! Promena polja ovde odmah pokaže (greškom kompajlera) gde se server i telefon više ne slažu.

pub mod scan;

pub use scan::{
    is_gs1_element_string, parse_expiration_date_from_text, parse_gs1_barcode_data,
    parse_gs1_expiration_date, parse_gs1_receipt_data, BarcodeRequest, Gs1BarcodeData,
    Gs1ReceiptData, Gs1ReceiptKind, StockReceiptRequest, StockReceiptResponse,
};
// Da telefon ne mora posebno da zavisi od `chrono`-a samo zbog roka trajanja
pub use chrono::NaiveDate;
