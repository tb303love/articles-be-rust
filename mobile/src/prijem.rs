//! Forma za prijem robe posle skena: količina, rok trajanja i broj serije.
//! Rok se bira u kalendaru - kasnije će ga popunjavati OCR, a kalendar ostaje kad OCR ne uspe.

use crate::datum::{Datum, Mesec};
use eframe::egui;
use shared::StockReceiptRequest;

const DANI_U_NEDELJI: [&str; 7] = ["Po", "Ut", "Sr", "Če", "Pe", "Su", "Ne"];
/// Visina dugmića - da se lako pogode prstom
const VISINA_DUGMETA: f32 = 48.0;

/// Stanje forme dok se popunjava
struct Prijem {
    barkod: String,
    kolicina: u32,
    /// `None` = roba bez roka trajanja
    rok: Option<Datum>,
    /// Prazna ako je nema
    serija: String,
}

impl Prijem {
    /// Zahtev u obliku koji prima server
    fn zahtev(&self) -> StockReceiptRequest {
        let serija = self.serija.trim();
        StockReceiptRequest {
            barcode: self.barkod.clone(),
            quantity: u64::from(self.kolicina),
            expiration_date: self.rok.map(Into::into),
            batch_number: (!serija.is_empty()).then(|| serija.to_string()),
        }
    }
}

pub enum Akcija {
    Nista,
    Sacuvaj(StockReceiptRequest),
    Odustani,
}

pub struct FormaPrijema {
    prijem: Prijem,
    danas: Datum,
    /// Mesec prikazan u kalendaru; `None` = kalendar je zatvoren
    kalendar: Option<Mesec>,
}

impl FormaPrijema {
    pub fn new(barkod: String) -> Self {
        let danas = Datum::danas();
        Self {
            prijem: Prijem { barkod, kolicina: 1, rok: None, serija: String::new() },
            danas,
            // Rok je obavezan podatak za većinu robe, pa se kalendar odmah otvara
            kalendar: Some(Mesec::od(danas)),
        }
    }

    pub fn barkod(&self) -> &str {
        &self.prijem.barkod
    }

    pub fn prikazi(&mut self, ui: &mut egui::Ui) -> Akcija {
        let mut akcija = Akcija::Nista;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label("Barkod");
            ui.label(egui::RichText::new(&self.prijem.barkod).size(28.0).strong());
            ui.add_space(12.0);

            self.prikazi_kolicinu(ui);
            ui.add_space(12.0);
            self.prikazi_rok(ui);
            ui.add_space(12.0);

            ui.label("Serija");
            ui.add(
                egui::TextEdit::singleline(&mut self.prijem.serija)
                    .hint_text("Broj serije (ako postoji)")
                    .min_size(egui::vec2(240.0, 40.0)),
            );
            ui.add_space(20.0);

            let moze = self.prijem.kolicina > 0;
            if ui.add_enabled(moze, dugme("Sačuvaj", 240.0)).clicked() {
                akcija = Akcija::Sacuvaj(self.prijem.zahtev());
            }
            ui.add_space(8.0);
            if ui.add(dugme("Odustani", 240.0)).clicked() {
                akcija = Akcija::Odustani;
            }
            ui.add_space(24.0);
        });
        akcija
    }

    fn prikazi_kolicinu(&mut self, ui: &mut egui::Ui) {
        ui.label("Količina");
        let kolicina = &mut self.prijem.kolicina;
        ui.horizontal(|ui| {
            centriraj_red(ui, 4.0 * 64.0 + 3.0 * ui.spacing().item_spacing.x);
            if ui.add(dugme("−", 64.0)).clicked() {
                *kolicina = kolicina.saturating_sub(1);
            }
            ui.add_sized(
                [64.0, VISINA_DUGMETA],
                egui::Label::new(egui::RichText::new(kolicina.to_string()).size(28.0).strong()),
            );
            if ui.add(dugme("+", 64.0)).clicked() {
                *kolicina = kolicina.saturating_add(1);
            }
            if ui.add(dugme("+10", 64.0)).clicked() {
                *kolicina = kolicina.saturating_add(10);
            }
        });
    }

    fn prikazi_rok(&mut self, ui: &mut egui::Ui) {
        ui.label("Rok trajanja");
        let natpis = match self.prijem.rok {
            Some(rok) => rok.to_string(),
            None if self.kalendar.is_some() => "Izaberi dan u kalendaru".into(),
            None => "Bez roka".into(),
        };
        ui.label(egui::RichText::new(natpis).size(24.0).strong());
        if self.prijem.rok.is_some_and(|rok| rok < self.danas) {
            ui.colored_label(ui.visuals().warn_fg_color, "Rok je već prošao!");
        }

        match self.kalendar {
            Some(mesec) => {
                let (mesec, izabran) = kalendar(ui, mesec, self.prijem.rok, self.danas);
                self.kalendar = Some(mesec);
                if let Some(dan) = izabran {
                    self.prijem.rok = Some(dan);
                    self.kalendar = None;
                }
                ui.add_space(4.0);
                if ui.add(dugme("Bez roka", 240.0)).clicked() {
                    self.prijem.rok = None;
                    self.kalendar = None;
                }
            }
            None => {
                if ui.add(dugme("Promeni rok", 240.0)).clicked() {
                    self.kalendar = Some(Mesec::od(self.prijem.rok.unwrap_or(self.danas)));
                }
            }
        }
    }
}

/// Mesečni kalendar. Vraća mesec koji treba prikazati sledeći put i izabran dan (ako je kliknut).
fn kalendar(ui: &mut egui::Ui, mut mesec: Mesec, izabran: Option<Datum>, danas: Datum) -> (Mesec, Option<Datum>) {
    let razmak = ui.spacing().item_spacing.x;
    // 7 kolona preko cele širine, ali ne šire od 64 px
    let polje = ((ui.available_width() - 6.0 * razmak) / 7.0).min(64.0);
    let sirina = 7.0 * polje + 6.0 * razmak;

    // Zaglavlje: « godina, ‹ mesec, naziv, mesec ›, godina »
    ui.horizontal(|ui| {
        centriraj_red(ui, sirina);
        if ui.add(dugme("«", polje)).clicked() {
            mesec = mesec.pomeri(-12);
        }
        if ui.add(dugme("‹", polje)).clicked() {
            mesec = mesec.pomeri(-1);
        }
        ui.add_sized(
            [3.0 * polje + 2.0 * razmak, VISINA_DUGMETA],
            egui::Label::new(egui::RichText::new(mesec.naziv()).strong()),
        );
        if ui.add(dugme("›", polje)).clicked() {
            mesec = mesec.pomeri(1);
        }
        if ui.add(dugme("»", polje)).clicked() {
            mesec = mesec.pomeri(12);
        }
    });

    ui.horizontal(|ui| {
        centriraj_red(ui, sirina);
        for naziv in DANI_U_NEDELJI {
            ui.add_sized([polje, 24.0], egui::Label::new(egui::RichText::new(naziv).weak()));
        }
    });

    let mut kliknut = None;
    let pomak = mesec.pomak_prvog();
    let polja = pomak + mesec.broj_dana();
    for red in 0..polja.div_ceil(7) {
        ui.horizontal(|ui| {
            centriraj_red(ui, sirina);
            for kolona in 0..7 {
                let Some(dan) = (red * 7 + kolona + 1).checked_sub(pomak).and_then(|d| mesec.dan(d)) else {
                    ui.add_space(polje + razmak);
                    continue;
                };
                let mut tekst = egui::RichText::new(dan.dan.to_string());
                if dan == danas {
                    tekst = tekst.underline().strong();
                }
                if dan < danas {
                    tekst = tekst.weak();
                }
                let odgovor = ui.add(
                    egui::Button::new(tekst)
                        .selected(izabran == Some(dan))
                        .min_size(egui::vec2(polje, VISINA_DUGMETA)),
                );
                if odgovor.clicked() {
                    kliknut = Some(dan);
                }
            }
        });
    }
    (mesec, kliknut)
}

fn dugme(tekst: &str, sirina: f32) -> egui::Button<'_> {
    egui::Button::new(tekst).min_size(egui::vec2(sirina, VISINA_DUGMETA))
}

/// `horizontal` red počinje uz levu ivicu - ovo ga centrira kad mu je poznata širina
fn centriraj_red(ui: &mut egui::Ui, sirina: f32) {
    ui.add_space(((ui.available_width() - sirina) / 2.0).max(0.0));
}
