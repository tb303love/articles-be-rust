use shared::{BarcodeRequest, StockReceiptRequest, StockReceiptResponse};

const BASE_URL: &str = "https://tvoj-server.rs"; // zameni svojom adresom
const SALES_PATH: &str = "/api/scans/sales";
const STOCK_RECEIPT_PATH: &str = "/api/scans/stock";

fn endpoint_url(path: &str) -> String {
    format!(
        "{}/{}",
        BASE_URL.trim_end_matches('/'),
        path.trim_start_matches('/')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_receipt_uses_backend_endpoint() {
        assert_eq!(
            endpoint_url(STOCK_RECEIPT_PATH),
            format!("{}/api/scans/stock", BASE_URL)
        );
    }

    #[test]
    fn sales_scan_uses_backend_endpoint() {
        assert_eq!(
            endpoint_url(SALES_PATH),
            format!("{}/api/scans/sales", BASE_URL)
        );
    }
}

/// Šalje prijem robe na server (`POST /api/stock-receipt` ili tvoja ruta)
pub fn posalji_prijem_robe(zahtev: StockReceiptRequest) -> Result<StockReceiptResponse, String> {
    let url = endpoint_url(STOCK_RECEIPT_PATH);

    let odgovor: StockReceiptResponse = ureq::post(&url)
        .send_json(&zahtev)
        .map_err(|e| format!("Mrežna greška: {}", e))?
        .body_mut()
        .read_json::<StockReceiptResponse>()
        .map_err(|e| format!("Neispravan odgovor servera: {}", e))?;

    Ok(odgovor)
}

/// Šalje skenirani barkod prodaje (`POST /api/scans/sales`)
pub fn posalji_sken_prodaje(barkod: String) -> Result<(), String> {
    let url = endpoint_url(SALES_PATH);
    let zahtev = BarcodeRequest { barcode: barkod };

    ureq::post(&url)
        .send_json(&zahtev)
        .map_err(|e| format!("Mrežna greška: {}", e))?;

    Ok(())
}
