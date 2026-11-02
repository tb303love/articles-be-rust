use crate::dekoder::Ocitano;
use crate::dozvola::{ima_dozvolu_kamere, trazi_dozvolu_kamere};
use crate::kamera::Kamera;
use crate::prijem::{Akcija, FormaPrijema};
use eframe::egui;
use shared::StockReceiptRequest;
use std::time::{Duration, Instant};
use winit::platform::android::activity::AndroidApp;

/// Koliko poslednjih očitavanja / prijema se prikazuje na ekranu
const BROJ_OCITANJA: usize = 10;
/// Odgovor na sistemski prozor za dozvolu ne stiže kao događaj, pa se dozvola proverava ovako često
const PROVERA_DOZVOLE: Duration = Duration::from_secs(1);
/// Posle zatvaranja forme telefon je često još uperen u isti artikal - njegov barkod se
/// ovoliko ignoriše, da se forma ne bi odmah ponovo otvorila
const PAUZA_POSLE_FORME: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dozvola {
    Odobrena,
    Nema,
    /// Sistemski prozor je otvoren - poslednja provera je bila u datom trenutku
    Ceka(Instant),
}

/// Šta se radi sa skeniranim barkodom
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rezim {
    /// Telefon je bežični skener za kasu na PC-ju
    Prodaja,
    /// Posle skena se popunjava forma (količina, rok, serija)
    Prijem,
}

/// Kamera i čitanje barkodova na telefonu, u dva režima rada.
/// Slanje skenova i prijema serveru dolazi u sledećem koraku.
pub struct SkenerApp {
    android: AndroidApp,
    dozvola: Dozvola,
    rezim: Rezim,
    kamera: Option<Kamera>,
    /// Kamera se ne pokreće ponovo sama posle greške - tek na dugme "Pokušaj ponovo"
    greska_kamere: Option<String>,
    pregled: Option<egui::TextureHandle>,
    /// Najnovije prvo
    ocitanja: Vec<Ocitano>,
    /// Otvorena forma za prijem - dok je otvorena, kamera je ugašena
    forma: Option<FormaPrijema>,
    /// Barkod poslednje zatvorene forme i kada je zatvorena
    zatvorena_forma: Option<(String, Instant)>,
    /// Sačuvani prijemi, najnoviji prvo (još se ne šalju serveru)
    prijemi: Vec<StockReceiptRequest>,
}

impl SkenerApp {
    pub fn new(android: AndroidApp) -> Self {
        let dozvola = if ima_dozvolu_kamere(&android) { Dozvola::Odobrena } else { Dozvola::Nema };
        Self {
            android,
            dozvola,
            rezim: Rezim::Prodaja,
            kamera: None,
            greska_kamere: None,
            pregled: None,
            ocitanja: Vec::new(),
            forma: None,
            zatvorena_forma: None,
            prijemi: Vec::new(),
        }
    }

    fn proveri_dozvolu(&mut self, ctx: &egui::Context) {
        if let Dozvola::Ceka(provereno) = self.dozvola {
            if provereno.elapsed() >= PROVERA_DOZVOLE {
                self.dozvola = if ima_dozvolu_kamere(&self.android) {
                    log::info!("Dozvola za kameru odobrena");
                    Dozvola::Odobrena
                } else {
                    Dozvola::Ceka(Instant::now())
                };
            }
            ctx.request_repaint_after(PROVERA_DOZVOLE);
        }
    }

    /// Pokreće kameru kad treba da radi, i preuzima od nje kadar za pregled i očitane kodove
    fn osvezi_kameru(&mut self, ctx: &egui::Context) {
        let treba_da_radi = self.dozvola == Dozvola::Odobrena
            && self.forma.is_none()
            && self.greska_kamere.is_none();
        if !treba_da_radi {
            self.kamera = None;
            self.pregled = None;
            return;
        }

        // Nit kamere se sama gasi posle greške ili kad je aplikacija bila u pozadini
        if let Some(kamera) = &self.kamera {
            if !kamera.radi() {
                self.greska_kamere = kamera.greska();
                self.kamera = None;
                if self.greska_kamere.is_some() {
                    self.pregled = None;
                    return;
                }
            }
        }
        let kamera = self.kamera.get_or_insert_with(Kamera::pokreni);

        if let Some(kadar) = kamera.novi_pregled() {
            let slika = egui::ColorImage::from_gray([kadar.sirina, kadar.visina], &kadar.pikseli);
            match &mut self.pregled {
                Some(tekstura) => tekstura.set(slika, egui::TextureOptions::LINEAR),
                None => {
                    self.pregled =
                        Some(ctx.load_texture("pregled-kamere", slika, egui::TextureOptions::LINEAR))
                }
            }
        }
        for ocitano in kamera.ocitanja() {
            match self.rezim {
                Rezim::Prodaja => self.ocitanja.insert(0, ocitano),
                Rezim::Prijem => {
                    let upravo_zatvoren = self.zatvorena_forma.as_ref().is_some_and(|(kod, kada)| {
                        *kod == ocitano.kod && kada.elapsed() < PAUZA_POSLE_FORME
                    });
                    if upravo_zatvoren {
                        continue;
                    }
                    // Prvi sken otvara formu, a kamera se gasi u sledećem kadru
                    log::info!("Prijem: {}", ocitano.kod);
                    self.forma = Some(FormaPrijema::new(ocitano.kod));
                    break;
                }
            }
        }
        self.ocitanja.truncate(BROJ_OCITANJA);

        // Kamera radi - crtaj stalno, da pregled bude živ
        ctx.request_repaint();
    }

    fn prikazi_dozvolu(&mut self, ui: &mut egui::Ui) {
        ui.label("Za skeniranje barkodova aplikaciji treba dozvola za kameru.");
        ui.add_space(12.0);
        let dugme = egui::Button::new("Dozvoli kameru").min_size(egui::vec2(240.0, 56.0));
        if ui.add(dugme).clicked() {
            trazi_dozvolu_kamere(&self.android);
            self.dozvola = Dozvola::Ceka(Instant::now());
        }
        if matches!(self.dozvola, Dozvola::Ceka(_)) {
            ui.add_space(12.0);
            ui.label("Ako se prozor za dozvolu ne pojavi, odobri kameru u\nPodešavanja > Aplikacije > Ogilenko skener > Dozvole.");
        }
    }

    fn prikazi_kameru(&mut self, ui: &mut egui::Ui) {
        if let Some(greska) = &self.greska_kamere {
            ui.colored_label(ui.visuals().error_fg_color, greska);
            ui.add_space(8.0);
            if ui.add(egui::Button::new("Pokušaj ponovo").min_size(egui::vec2(240.0, 56.0))).clicked() {
                self.greska_kamere = None;
            }
            return;
        }

        if let Some(tekstura) = &self.pregled {
            // Pregled zauzima širinu ekrana, ali najviše pola visine (ispod su očitavanja)
            let [w, h] = tekstura.size().map(|d| d as f32);
            let sirina = ui.available_width().min(ui.available_height() * 0.5 * w / h);
            ui.image((tekstura.id(), egui::vec2(sirina, sirina * h / w)));
        } else {
            ui.add_space(48.0);
            ui.spinner();
            ui.label("Pokrećem kameru...");
        }
    }

    fn prikazi_izbor_rezima(&mut self, ui: &mut egui::Ui) {
        let razmak = ui.spacing().item_spacing.x;
        let sirina = ((ui.available_width() - razmak) / 2.0).min(180.0);
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - 2.0 * sirina - razmak) / 2.0).max(0.0));
            for (rezim, natpis) in [(Rezim::Prodaja, "Prodaja"), (Rezim::Prijem, "Prijem robe")] {
                let dugme = egui::Button::new(egui::RichText::new(natpis).size(18.0))
                    .selected(self.rezim == rezim)
                    .min_size(egui::vec2(sirina, 48.0));
                if ui.add(dugme).clicked() {
                    self.rezim = rezim;
                }
            }
        });
    }

    fn prikazi_ocitanja(&self, ui: &mut egui::Ui) {
        let Some((poslednje, ranija)) = self.ocitanja.split_first() else {
            ui.label("Usmeri kameru na barkod - ide na kasu.");
            return;
        };
        ui.label(egui::RichText::new(&poslednje.kod).size(28.0).strong());
        ui.label(&poslednje.format);
        ui.add_space(8.0);
        for ocitano in ranija {
            ui.label(egui::RichText::new(&ocitano.kod).weak());
        }
    }

    fn prikazi_prijeme(&self, ui: &mut egui::Ui) {
        if self.prijemi.is_empty() {
            ui.label("Skeniraj artikal koji primaš.");
            return;
        }
        for prijem in &self.prijemi {
            let rok = prijem
                .expiration_date
                .map_or("bez roka".into(), |rok| format!("rok {}", rok.format("%d.%m.%Y.")));
            let serija = prijem.batch_number.as_ref().map_or(String::new(), |s| format!(", serija {s}"));
            ui.label(format!("{} × {}, {rok}{serija}", prijem.barcode, prijem.quantity));
        }
    }

    fn prikazi_formu(&mut self, ui: &mut egui::Ui) {
        let Some(forma) = &mut self.forma else { return };
        let barkod = match forma.prikazi(ui) {
            Akcija::Nista => return,
            Akcija::Sacuvaj(prijem) => {
                // TODO: slanje serveru kad se dogovori povezivanje telefona sa serverom
                log::info!("Prijem sačuvan (lokalno): {prijem:?}");
                let barkod = prijem.barcode.clone();
                self.prijemi.insert(0, prijem);
                self.prijemi.truncate(BROJ_OCITANJA);
                barkod
            }
            Akcija::Odustani => forma.barkod().to_string(),
        };
        self.forma = None;
        self.zatvorena_forma = Some((barkod, Instant::now()));
    }
}

impl eframe::App for SkenerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.proveri_dozvolu(&ctx);
        self.osvezi_kameru(&ctx);

        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            ui.heading("Ogilenko skener");
            ui.add_space(12.0);
            if self.dozvola != Dozvola::Odobrena {
                self.prikazi_dozvolu(ui);
                return;
            }
            if self.forma.is_some() {
                ui.heading("Prijem robe");
                ui.add_space(8.0);
                self.prikazi_formu(ui);
                return;
            }

            self.prikazi_izbor_rezima(ui);
            ui.add_space(8.0);
            self.prikazi_kameru(ui);
            ui.add_space(16.0);
            match self.rezim {
                Rezim::Prodaja => self.prikazi_ocitanja(ui),
                Rezim::Prijem => self.prikazi_prijeme(ui),
            }
        });
    }
}
