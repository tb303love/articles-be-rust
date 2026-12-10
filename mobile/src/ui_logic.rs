use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
    time::Duration,
};

use chrono::{Datelike, Local, NaiveDate};
use rxing::BarcodeFormat;
use shared::StockReceiptRequest;
use slint::{ComponentHandle, Model, ModelRc, VecModel, Weak};

use crate::{
    api,
    barcode::{klasifikuj_barkod, naziv_formata, tekst_za_dijagnostiku, DecodedBarcode},
    Date, OgilenkoWindow, PrijemSken,
};

fn je_ean_format(format: BarcodeFormat) -> bool {
    matches!(format, BarcodeFormat::EAN_8 | BarcodeFormat::EAN_13)
}

fn je_ean_vrednost(barkod: &str) -> bool {
    let cifre = barkod.as_bytes();
    if !matches!(cifre.len(), 8 | 13) || !cifre.iter().all(|cifra| cifra.is_ascii_digit()) {
        return false;
    }

    let suma: u32 = cifre[..cifre.len() - 1]
        .iter()
        .rev()
        .enumerate()
        .map(|(indeks, cifra)| u32::from(*cifra - b'0') * if indeks % 2 == 0 { 3 } else { 1 })
        .sum();

    (10 - suma % 10) % 10 == u32::from(cifre[cifre.len() - 1] - b'0')
}

pub fn inicijalizuj_prijem_model(ui: &OgilenkoWindow) {
    let prijem_model = Rc::new(VecModel::<PrijemSken>::default());
    ui.set_prijem_skenovi(ModelRc::from(prijem_model));

    let danas = Local::now().date_naive();
    ui.set_prijem_date(slint_date(danas));
}

pub fn obradi_skenirani_barkod(
    ui: &OgilenkoWindow,
    sken: DecodedBarcode,
    ocr_aktivan: &AtomicBool,
    sesija: &AtomicU32,
) {
    let barkod = sken.text.trim().to_string();
    if barkod.is_empty() {
        return;
    }
    let klasifikacija = klasifikuj_barkod(sken.format, &sken.text);

    if ui.get_aktivni_tab() != 1 {
        ui.set_prodaja_toast_barkod(barkod.clone().into());
        ui.set_prodaja_toast_otvoren(true);
        let sekvenca = ui.get_prodaja_toast_sekvenca().wrapping_add(1);
        ui.set_prodaja_toast_sekvenca(sekvenca);
        let ui_weak_toast = ui.as_weak();
        slint::Timer::single_shot(Duration::from_secs(2), move || {
            if let Some(ui) = ui_weak_toast.upgrade() {
                if ui.get_prodaja_toast_sekvenca() == sekvenca {
                    ui.set_prodaja_toast_otvoren(false);
                }
            }
        });
        std::thread::spawn(move || {
            if let Err(error) = api::posalji_sken_prodaje(barkod) {
                log::warn!("Slanje prodajnog barkoda nije uspelo: {error}");
            }
        });
        return;
    }

    if ui.get_prijem_barkod().as_str() == barkod {
        return;
    }

    let ean = je_ean_format(sken.format);
    sesija.fetch_add(1, Ordering::AcqRel);
    ui.set_prijem_modal_otvoren(false);
    ui.set_prijem_barkod(barkod.clone().into());
    ui.set_prijem_kod_podrzan(ean);
    dodaj_prijem_sken(ui, klasifikacija.name, &barkod, sken.format, ean);

    if !ean {
        ocr_aktivan.store(false, Ordering::Release);
        ui.set_prijem_rok("".into());
        ui.set_prijem_artikal_barkod("".into());
        ui.set_prijem_kolicina("".into());
        ui.set_prijem_serija("".into());
        ui.set_prijem_status(
            "Trenutno je podržan samo EAN-8 ili EAN-13. Skenirajte EAN barkod artikla.".into(),
        );
        return;
    }

    ui.set_prijem_artikal_barkod(barkod.into());
    ui.set_prijem_kolicina("".into());
    ui.set_prijem_rok("".into());
    ui.set_prijem_serija("".into());
    ocr_aktivan.store(false, Ordering::Release);
    ui.set_prijem_status(
        "EAN je skeniran. Unesite količinu, izaberite rok trajanja u kalendaru; lot je opcioni."
            .into(),
    );
}

fn dodaj_prijem_sken(
    ui: &OgilenkoWindow,
    tip: &str,
    barkod: &str,
    format: BarcodeFormat,
    ean: bool,
) {
    let model_rc = ui.get_prijem_skenovi();
    let Some(model) = model_rc.as_any().downcast_ref::<VecModel<PrijemSken>>() else {
        return;
    };

    let mut detalji = vec![
        format!("Prepoznati tip: {tip}"),
        format!("Format dekodera: {}", naziv_formata(format)),
        format!("Očitani sadržaj: {}", tekst_za_dijagnostiku(barkod)),
    ];

    if ean {
        detalji.push(format!("GTIN: {barkod}"));
        detalji.push("Količina i rok se unose ručno; lot je opcioni.".into());
    } else {
        detalji.push("Prijem trenutno podržava samo EAN-8 i EAN-13.".into());
    }

    let vreme = Local::now().format("%H:%M:%S").to_string();
    model.insert(
        0,
        PrijemSken {
            vreme: vreme.into(),
            tip: tip.into(),
            detalji: detalji.join("\n\n").into(),
        },
    );
    if model.row_count() > 25 {
        model.remove(25);
    }
}

pub fn povezi_prijem_callback(
    ui: &OgilenkoWindow,
    ocr_aktivan: Arc<AtomicBool>,
    sesija: Arc<AtomicU32>,
) {
    let ui_weak_prijem: Weak<OgilenkoWindow> = ui.as_weak();
    let ui_weak_skeniranje = ui.as_weak();
    let ui_weak_kalendar = ui_weak_prijem.clone();
    let ocr_za_ponovni_sken = Arc::clone(&ocr_aktivan);
    let sesija_za_ponovni_sken = Arc::clone(&sesija);
    let ocr_za_kalendar = Arc::clone(&ocr_aktivan);
    let sesija_za_kalendar = Arc::clone(&sesija);

    ui.on_ponovi_prijem_sken(move || {
        let Some(u) = ui_weak_skeniranje.upgrade() else {
            return;
        };
        sesija_za_ponovni_sken.fetch_add(1, Ordering::AcqRel);
        ocr_za_ponovni_sken.store(false, Ordering::Release);
        resetuj_prijem_sken(&u);
        u.set_prijem_status("Usmerite kameru ka EAN-8 ili EAN-13 barkodu artikla.".into());
    });

    ui.on_rok_izabran(move |year, month, day| {
        let Some(u) = ui_weak_kalendar.upgrade() else {
            return;
        };
        let Some(datum) = NaiveDate::from_ymd_opt(year, month as u32, day as u32) else {
            u.set_prijem_status("Greška: izabrani datum nije ispravan.".into());
            return;
        };

        sesija_za_kalendar.fetch_add(1, Ordering::AcqRel);
        ocr_za_kalendar.store(false, Ordering::Release);
        postavi_prijem_datum(&u, datum);
        u.set_prijem_status("Datum roka izabran u kalendaru.".into());
    });

    ui.on_posalji_prijem(move |barkod, kolicina, rok, serija| {
        let Some(u) = ui_weak_prijem.upgrade() else {
            return;
        };

        if !u.get_prijem_kod_podrzan() {
            u.set_prijem_status("Prijem trenutno podržava samo EAN-8 i EAN-13.".into());
            return;
        }

        if !je_ean_vrednost(barkod.trim()) {
            u.set_prijem_status("Unesite ispravan EAN-8 ili EAN-13 barkod.".into());
            return;
        }

        sesija.fetch_add(1, Ordering::AcqRel);
        ocr_aktivan.store(false, Ordering::Release);

        // 1. Validacija barkoda
        let barcode = barkod.trim().to_string();
        if barcode.is_empty() {
            u.set_prijem_status("Greška: Unesite ili skenirajte barkod.".into());
            return;
        }

        // 2. Parsiranje količine u `u64`
        let quantity: u64 = match kolicina.trim().parse() {
            Ok(q) if q > 0 => q,
            _ => {
                u.set_prijem_status("Greška: Količina mora biti pozitivan broj.".into());
                return;
            }
        };

        // 3. Parsiranje roka trajanja (`YYYY-MM-DD`)
        let rok_str = rok.trim();
        let expiration_date = match NaiveDate::parse_from_str(rok_str, "%Y-%m-%d") {
            Ok(date) => Some(date),
            Err(_) if rok_str.is_empty() => {
                u.set_prijem_status("Izaberite rok trajanja u kalendaru.".into());
                return;
            }
            Err(_) => {
                u.set_prijem_status("Uneti rok nije ispravan. Izaberite datum u kalendaru.".into());
                return;
            }
        };

        // 4. Opcioni broj serije
        let serija_str = serija.trim();
        let batch_number = if serija_str.is_empty() {
            None
        } else {
            Some(serija_str.to_string())
        };

        let zahtev = StockReceiptRequest {
            barcode,
            quantity,
            expiration_date,
            batch_number,
        };

        u.set_prijem_status("Šaljem na server...".into());
        let ui_copy = ui_weak_prijem.clone();

        std::thread::spawn(move || {
            let rezultat = api::posalji_prijem_robe(zahtev);

            let _ = slint::invoke_from_event_loop(move || {
                if let Some(u) = ui_copy.upgrade() {
                    match rezultat {
                        Ok(res) => {
                            u.set_prijem_status(
                                format!(
                                    "Uspešno: {} (novo stanje: {})",
                                    res.article_name, res.total_quantity
                                )
                                .into(),
                            );
                            resetuj_prijem_sken(&u);
                        }
                        Err(err) => {
                            u.set_prijem_status(format!("Greška: {}", err).into());
                        }
                    }
                }
            });
        });
    });
}

fn resetuj_prijem_sken(ui: &OgilenkoWindow) {
    ui.set_prijem_barkod("".into());
    ui.set_prijem_artikal_barkod("".into());
    ui.set_prijem_kod_podrzan(true);
    ui.set_prijem_kolicina("".into());
    ui.set_prijem_rok("".into());
    ui.set_prijem_serija("".into());
}

pub fn postavi_ocr_rok(ui: &OgilenkoWindow, datum: NaiveDate) {
    postavi_prijem_datum(ui, datum);
    ui.set_prijem_status("Rok trajanja je prepoznat OCR-om. Proverite datum pre čuvanja.".into());
}

pub fn prijavi_ocr_gresku(ui: &OgilenkoWindow) {
    ui.set_prijem_status("OCR nije dostupan. Izaberite datum roka trajanja kalendarom.".into());
}

fn postavi_prijem_datum(ui: &OgilenkoWindow, datum: NaiveDate) {
    ui.set_prijem_rok(datum.format("%Y-%m-%d").to_string().into());
    ui.set_prijem_date(slint_date(datum));
}

fn slint_date(datum: NaiveDate) -> Date {
    Date {
        day: datum.day() as i32,
        month: datum.month() as i32,
        year: datum.year(),
    }
}

#[cfg(test)]
mod tests {
    use super::{je_ean_format, je_ean_vrednost};
    use rxing::BarcodeFormat;

    #[test]
    fn prepoznaju_se_ean_8_i_ean_13_formati() {
        assert!(je_ean_format(BarcodeFormat::EAN_8));
        assert!(je_ean_format(BarcodeFormat::EAN_13));
        assert!(!je_ean_format(BarcodeFormat::CODE_128));
        assert!(!je_ean_format(BarcodeFormat::DATA_MATRIX));
    }

    #[test]
    fn dozvoljene_su_samo_numericke_ean_vrednosti_od_8_ili_13_cifara() {
        assert!(je_ean_vrednost("96385074"));
        assert!(je_ean_vrednost("4006381333931"));
        assert!(!je_ean_vrednost("1234567"));
        assert!(!je_ean_vrednost("12345678901234"));
        assert!(!je_ean_vrednost("1234abcd"));
        assert!(!je_ean_vrednost("96385075"));
    }
}
