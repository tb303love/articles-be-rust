//! Zadnja kamera preko NDK Camera2 API-ja (bez Jave).
//!
//! Kamera piše kadrove u `AImageReader`. Posebna nit uzima najnoviji kadar, iz Y ravni pravi
//! sivi kadar za pregled na ekranu i traži barkod u njemu. Nit sama gasi kameru kad UI
//! prestane da crta (aplikacija ode u pozadinu), a UI je posle ponovo pokreće.

use crate::camera2::{Menadzer, Metapodaci, Snimanje};
use crate::dekoder::{Dekoder, FilterPonavljanja, Ocitano};
use crate::slika::{izaberi_velicinu, SiviKadar};
use ndk::media::image_reader::{AcquireResult, Image, ImageFormat, ImageReader};
use ndk_sys as ffi;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// 720p je dovoljno oštro za EAN-13 sa ~15 cm, a dekodiranje ostaje brzo
const ZELJENA_VELICINA: (i32, i32) = (1280, 720);
/// Pregled na ekranu ne mora biti pune rezolucije
const UMANJENJE_PREGLEDA: usize = 2;
/// Ako UI ovoliko dugo ne preuzme kadar (aplikacija je u pozadini), kamera se gasi
const NEAKTIVNOST_UI: Duration = Duration::from_secs(2);
/// Isti barkod se ponovo prijavljuje tek kad ga kamera ovoliko dugo ne vidi
const PAUZA_ISTOG_KODA: Duration = Duration::from_millis(1500);
/// U koliko kadrova zaredom dekoder mora da pročita isti kod da bi se prijavio -
/// odbacuje pogrešna čitanja kad kamera uhvati samo deo barkoda (npr. EAN-8 kao UPC-E)
const POTVRDA_KADROVA: u32 = 3;

/// Postavljaju je povratni pozivi kamere (druga aplikacija je uzela kameru, greška uređaja).
/// Statička je, jer kamera može da pozove callback i posle gašenja niti - a otvorena je
/// najviše jedna kamera u isto vreme.
static KAMERA_PREKINUTA: AtomicBool = AtomicBool::new(false);

struct Deljeno {
    /// Najnoviji kadar za ekran - UI ga preuzima (`take`)
    pregled: Option<SiviKadar>,
    /// Kada je UI poslednji put preuzeo kadar
    ui_ziv: Instant,
    greska: Option<String>,
}

/// Pokrenuta kamera. Gasi se kad se objekat odbaci (`drop`).
pub struct Kamera {
    zaustavi: Arc<AtomicBool>,
    deljeno: Arc<Mutex<Deljeno>>,
    ocitanja: Receiver<Ocitano>,
    nit: Option<JoinHandle<()>>,
}

impl Kamera {
    pub fn pokreni() -> Self {
        let zaustavi = Arc::new(AtomicBool::new(false));
        let deljeno = Arc::new(Mutex::new(Deljeno {
            pregled: None,
            ui_ziv: Instant::now(),
            greska: None,
        }));
        let (posiljalac, ocitanja) = mpsc::channel();

        let nit = {
            let zaustavi = Arc::clone(&zaustavi);
            let deljeno = Arc::clone(&deljeno);
            thread::Builder::new()
                .name("kamera".into())
                .spawn(move || {
                    if let Err(greska) = snimaj(&zaustavi, &deljeno, &posiljalac) {
                        log::error!("Kamera: {greska}");
                        zakljucaj(&deljeno).greska = Some(greska);
                    }
                    log::info!("Kamera ugašena");
                })
                .expect("pokretanje niti kamere")
        };

        Self { zaustavi, deljeno, ocitanja, nit: Some(nit) }
    }

    /// UI ovo poziva u svakom kadru - time javlja da je živ i preuzima novi pregled (ako ga ima)
    pub fn novi_pregled(&self) -> Option<SiviKadar> {
        let mut deljeno = zakljucaj(&self.deljeno);
        deljeno.ui_ziv = Instant::now();
        deljeno.pregled.take()
    }

    /// Barkodovi pročitani od prošlog poziva
    pub fn ocitanja(&self) -> impl Iterator<Item = Ocitano> + '_ {
        self.ocitanja.try_iter()
    }

    pub fn radi(&self) -> bool {
        self.nit.as_ref().is_some_and(|nit| !nit.is_finished())
    }

    pub fn greska(&self) -> Option<String> {
        zakljucaj(&self.deljeno).greska.clone()
    }
}

impl Drop for Kamera {
    fn drop(&mut self) {
        self.zaustavi.store(true, Ordering::Relaxed);
        if let Some(nit) = self.nit.take() {
            let _ = nit.join();
        }
    }
}

/// Mutex se ne može "otrovati" na način koji nam smeta - podaci su uvek u ispravnom stanju
fn zakljucaj(deljeno: &Mutex<Deljeno>) -> std::sync::MutexGuard<'_, Deljeno> {
    deljeno.lock().unwrap_or_else(|e| e.into_inner())
}

fn snimaj(
    zaustavi: &AtomicBool,
    deljeno: &Mutex<Deljeno>,
    posiljalac: &Sender<Ocitano>,
) -> Result<(), String> {
    let kamera = OtvorenaKamera::otvori()?;
    let mut dekoder = Dekoder::new();
    let mut filter = FilterPonavljanja::new(PAUZA_ISTOG_KODA, POTVRDA_KADROVA);

    while !zaustavi.load(Ordering::Relaxed) {
        if KAMERA_PREKINUTA.load(Ordering::Relaxed) {
            return Err("Kamera je prekinuta (možda ju je zauzela druga aplikacija).".into());
        }
        if zakljucaj(deljeno).ui_ziv.elapsed() > NEAKTIVNOST_UI {
            log::info!("Ekran se ne crta (aplikacija u pozadini) - gasim kameru");
            return Ok(());
        }

        let slika = match kamera.citac.acquire_latest_image() {
            Ok(AcquireResult::Image(slika)) => slika,
            Ok(_) => {
                // Kamera još nije poslala novi kadar
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(e) => return Err(format!("Čitanje kadra nije uspelo: {e:?}")),
        };
        // Kadar se kopira i bafer odmah vraća kameri, da ne bi stala dok traje dekodiranje
        let kadar = sivi_kadar(&slika)?;
        drop(slika);
        let kadar = kadar.rotiraj(kamera.orijentacija);

        zakljucaj(deljeno).pregled = Some(kadar.umanji(UMANJENJE_PREGLEDA));

        if let Some(ocitano) = dekoder.dekodiraj(&kadar) {
            if filter.propusti(&ocitano.kod, Instant::now()) {
                log::info!("Očitan {}: {}", ocitano.format, ocitano.kod);
                if posiljalac.send(ocitano).is_err() {
                    return Ok(()); // UI je odbacio kameru
                }
            }
        }
    }
    Ok(())
}

/// Y ravan (osvetljenost) YUV_420_888 kadra
fn sivi_kadar(slika: &Image) -> Result<SiviKadar, String> {
    let greska = |e| format!("Neispravan kadar kamere: {e:?}");
    let sirina = slika.width().map_err(greska)? as usize;
    let visina = slika.height().map_err(greska)? as usize;
    let korak_reda = slika.plane_row_stride(0).map_err(greska)? as usize;
    let ravan = slika.plane_data(0).map_err(greska)?;
    SiviKadar::iz_ravni(ravan, sirina, visina, korak_reda)
        .ok_or_else(|| "Y ravan kadra je manja od očekivane.".into())
}

/// Podaci o zadnjoj kameri pročitani iz njenih karakteristika
struct ZadnjaKamera {
    id: CString,
    /// Za koliko stepeni treba rotirati kadar da bi bio uspravan u portretu
    orijentacija: i32,
    /// Veličine u kojima kamera može da daje YUV_420_888 kadrove
    velicine: Vec<(i32, i32)>,
}

struct OtvorenaKamera {
    /// Navedeno pre čitača, pa se gasi pre njega - kamera ne sme da piše u ugašen čitač
    _snimanje: Snimanje,
    citac: ImageReader,
    orijentacija: i32,
}

impl OtvorenaKamera {
    fn otvori() -> Result<Self, String> {
        KAMERA_PREKINUTA.store(false, Ordering::Relaxed);

        let menadzer = Menadzer::novi()?;
        let zadnja = nadji_zadnju_kameru(&menadzer)?;
        let (sirina, visina) = izaberi_velicinu(&zadnja.velicine, ZELJENA_VELICINA)
            .ok_or("Kamera ne podržava YUV kadrove.")?;
        log::info!(
            "Zadnja kamera {:?}: {sirina}x{visina}, orijentacija {}°",
            zadnja.id,
            zadnja.orijentacija
        );

        // Kadar se uzima čim stigne, pa su 2 bafera dovoljna (jedan kod nas, jedan kod kamere)
        let citac = ImageReader::new(sirina, visina, ImageFormat::YUV_420_888, 2)
            .map_err(|e| format!("AImageReader: {e:?}"))?;
        let prozor = citac.window().map_err(|e| format!("AImageReader prozor: {e:?}"))?;

        let snimanje = Snimanje::pokreni(menadzer, &zadnja.id, prozor, &KAMERA_PREKINUTA)?;
        Ok(Self { _snimanje: snimanje, citac, orijentacija: zadnja.orijentacija })
    }
}

fn nadji_zadnju_kameru(menadzer: &Menadzer) -> Result<ZadnjaKamera, String> {
    let zadnja_strana = ffi::acamera_metadata_enum_acamera_lens_facing::ACAMERA_LENS_FACING_BACK.0 as u8;
    for id in menadzer.kamere()? {
        let Ok(meta) = menadzer.karakteristike(&id) else {
            continue;
        };
        let strana = meta.u8(ffi::acamera_metadata_tag::ACAMERA_LENS_FACING).and_then(|v| v.first().copied());
        if strana == Some(zadnja_strana) {
            let orijentacija = meta
                .i32(ffi::acamera_metadata_tag::ACAMERA_SENSOR_ORIENTATION)
                .and_then(|v| v.first().copied())
                .unwrap_or(0);
            return Ok(ZadnjaKamera { id, orijentacija, velicine: yuv_velicine(&meta) });
        }
    }
    Err("Telefon nema zadnju kameru.".into())
}

/// Izlazne veličine za YUV_420_888 - konfiguracije su četvorke (format, širina, visina, ulaz/izlaz)
fn yuv_velicine(meta: &Metapodaci) -> Vec<(i32, i32)> {
    let Some(konfiguracije) = meta.i32(ffi::acamera_metadata_tag::ACAMERA_SCALER_AVAILABLE_STREAM_CONFIGURATIONS)
    else {
        return Vec::new();
    };
    let izlaz = ffi::acamera_metadata_enum_acamera_scaler_available_stream_configurations::ACAMERA_SCALER_AVAILABLE_STREAM_CONFIGURATIONS_OUTPUT.0 as i32;
    let yuv = i32::from(ImageFormat::YUV_420_888);
    konfiguracije
        .chunks_exact(4)
        .filter(|c| c[0] == yuv && c[3] == izlaz)
        .map(|c| (c[1], c[2]))
        .collect()
}
