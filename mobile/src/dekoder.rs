//! Čitanje barkoda iz sivog kadra (rxing, Rust port ZXing-a). Ne zavisi od Androida.

use crate::slika::SiviKadar;
use rxing::common::HybridBinarizer;
use rxing::{BarcodeFormat, BinaryBitmap, DecodeHints, Luma8Source, MultiFormatReader, Reader};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Jedan pročitan barkod
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ocitano {
    pub kod: String,
    /// Npr. "ean 13" - samo za prikaz i logove
    pub format: String,
}

pub struct Dekoder {
    citac: MultiFormatReader,
    saveti: DecodeHints,
    /// Samo EAN/UPC-A - za proveru kadra u kom je pročitan UPC-E
    saveti_bez_upce: DecodeHints,
}

impl Dekoder {
    pub fn new() -> Self {
        // Samo formati koji se sreću na robi u radnji - manje formata, brže dekodiranje
        let formati = HashSet::from([
            BarcodeFormat::EAN_13,
            BarcodeFormat::EAN_8,
            BarcodeFormat::UPC_A,
            BarcodeFormat::UPC_E,
            BarcodeFormat::CODE_128,
            BarcodeFormat::CODE_39,
            BarcodeFormat::ITF,
            BarcodeFormat::QR_CODE,
        ]);
        let ean = HashSet::from([BarcodeFormat::EAN_13, BarcodeFormat::EAN_8, BarcodeFormat::UPC_A]);
        let saveti = |formati| DecodeHints {
            PossibleFormats: Some(formati),
            // Probaj i rotiran kadar - barkod ne mora biti vodoravan u odnosu na telefon
            TryHarder: Some(true),
            ..Default::default()
        };
        Self { citac: MultiFormatReader::default(), saveti: saveti(formati), saveti_bez_upce: saveti(ean) }
    }

    /// `None` ako u kadru nema (čitljivog) barkoda - to je uobičajen slučaj, ne greška
    pub fn dekodiraj(&mut self, kadar: &SiviKadar) -> Option<Ocitano> {
        let izvor =
            Luma8Source::new_with_slice(&kadar.pikseli, kadar.sirina as u32, kadar.visina as u32)
                .ok()?;
        let mut bitmapa = BinaryBitmap::new(HybridBinarizer::new(izvor));
        let mut rezultat = self.citac.decode_with_hints(&mut bitmapa, &self.saveti).ok()?;
        // Dekoder vraća prvi red slike koji uspe. Na redu gde EAN-8 ne prođe, deo njegovih crta
        // ponekad prođe kao UPC-E - i to dosledno, pod istim uglom kroz više kadrova. Zato se
        // isti kadar proverava bez UPC-E: ako se u njemu čita EAN/UPC-A, to je pravi barkod.
        // Pravi UPC-E se nikad ne čita kao EAN, pa podrška za UPC-E ostaje.
        if *rezultat.getBarcodeFormat() == BarcodeFormat::UPC_E {
            if let Ok(ean) = self.citac.decode_with_hints(&mut bitmapa, &self.saveti_bez_upce) {
                rezultat = ean;
            }
        }
        Some(Ocitano {
            kod: rezultat.getText().to_string(),
            format: rezultat.getBarcodeFormat().to_string(),
        })
    }
}

/// Kod koji je dekoder pročitao, sa brojem kadrova u kojima je viđen
struct Vidjen {
    kod: String,
    broj: u32,
    vreme: Instant,
}

/// Odlučuje koje očitavanje se prijavljuje:
/// - kod se prijavljuje tek kad ga dekoder pročita `potvrda` puta zaredom. Kad uhvati samo deo
///   barkoda, dekoder ponekad vrati pogrešan kod (npr. EAN-8 pročitan kao UPC-E), ali svaki put
///   drugačiji, pa takav kod nikad ne skupi potvrde.
/// - kamera isti barkod vidi u desetinama kadrova zaredom, a prijavljujemo ga samo jednom.
///   Ponovo se prijavljuje tek kad ga kamera ne vidi duže od `pauza` (npr. kad se skeniraju
///   dva ista artikla jedan za drugim).
pub struct FilterPonavljanja {
    pauza: Duration,
    potvrda: u32,
    /// Kod koji skuplja potvrde
    kandidat: Option<Vidjen>,
    /// Poslednji prijavljen kod - pogrešno očitavanje između dva kadra ne poništava ga,
    /// pa se isti barkod ne prijavljuje dvaput
    prijavljen: Option<Vidjen>,
}

impl FilterPonavljanja {
    pub fn new(pauza: Duration, potvrda: u32) -> Self {
        Self { pauza, potvrda: potvrda.max(1), kandidat: None, prijavljen: None }
    }

    /// `true` ako je očitavanje potvrđeno, novo i treba ga prijaviti
    pub fn propusti(&mut self, kod: &str, sada: Instant) -> bool {
        let pauza = self.pauza;
        let skoro_vidjen = |v: &Vidjen| v.kod == kod && sada.duration_since(v.vreme) < pauza;

        if let Some(prijavljen) = self.prijavljen.as_mut().filter(|v| skoro_vidjen(v)) {
            // Vreme se osvežava, pa pauza teče od poslednjeg kadra u kom je viđen
            prijavljen.vreme = sada;
            return false;
        }

        let broj = match self.kandidat.as_mut().filter(|v| skoro_vidjen(v)) {
            Some(kandidat) => {
                kandidat.broj += 1;
                kandidat.vreme = sada;
                kandidat.broj
            }
            None => {
                self.kandidat = Some(Vidjen { kod: kod.to_string(), broj: 1, vreme: sada });
                1
            }
        };
        if broj < self.potvrda {
            return false;
        }
        self.kandidat = None;
        self.prijavljen = Some(Vidjen { kod: kod.to_string(), broj, vreme: sada });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rxing::{MultiFormatWriter, Writer};

    /// Iscrtava barkod u sivi kadar sa belom ivicom oko njega (kao na pravoj etiketi)
    fn nacrtaj(kod: &str, format: BarcodeFormat, sirina: i32, visina: i32) -> SiviKadar {
        let matrica = MultiFormatWriter.encode(kod, &format, sirina, visina).unwrap();
        let ivica = 40;
        let (w, h) = (matrica.width() as usize, matrica.height() as usize);
        let sirina = w + 2 * ivica;
        let visina = h + 2 * ivica;
        let mut pikseli = vec![255u8; sirina * visina];
        for y in 0..h {
            for x in 0..w {
                if matrica.get(x as u32, y as u32) {
                    pikseli[(y + ivica) * sirina + x + ivica] = 0;
                }
            }
        }
        SiviKadar { sirina, visina, pikseli }
    }

    #[test]
    fn cita_ean13() {
        let kadar = nacrtaj("4006381333931", BarcodeFormat::EAN_13, 400, 150);
        let ocitano = Dekoder::new().dekodiraj(&kadar).expect("EAN-13 nije pročitan");
        assert_eq!(ocitano.kod, "4006381333931");
        assert_eq!(ocitano.format, BarcodeFormat::EAN_13.to_string());
    }

    /// Kadrovi jedan ispod drugog (iste širine)
    fn spoji(kadrovi: &[SiviKadar]) -> SiviKadar {
        let sirina = kadrovi[0].sirina;
        assert!(kadrovi.iter().all(|k| k.sirina == sirina));
        SiviKadar {
            sirina,
            visina: kadrovi.iter().map(|k| k.visina).sum(),
            pikseli: kadrovi.iter().flat_map(|k| k.pikseli.iter().copied()).collect(),
        }
    }

    #[test]
    fn cita_pravi_upce() {
        let kadar = nacrtaj("01234565", BarcodeFormat::UPC_E, 300, 150);
        let ocitano = Dekoder::new().dekodiraj(&kadar).expect("UPC-E nije pročitan");
        assert_eq!(ocitano.kod, "01234565");
        assert_eq!(ocitano.format, BarcodeFormat::UPC_E.to_string());
    }

    #[test]
    fn upce_ne_istiskuje_ean8_iz_istog_kadra() {
        // Dekoder počinje od srednjeg reda, gde je UPC-E - ali EAN-8 u kadru ima prednost
        let ean8 = nacrtaj("86042192", BarcodeFormat::EAN_8, 300, 150);
        let upce = nacrtaj("01234565", BarcodeFormat::UPC_E, 300, 150);
        let kadar = spoji(&[ean8.clone(), upce, ean8]);
        let ocitano = Dekoder::new().dekodiraj(&kadar).expect("ništa nije pročitano");
        assert_eq!(ocitano.kod, "86042192");
        assert_eq!(ocitano.format, BarcodeFormat::EAN_8.to_string());
    }

    #[test]
    fn cita_code128_i_qr() {
        let mut dekoder = Dekoder::new();
        let kadar = nacrtaj("ART-00042", BarcodeFormat::CODE_128, 400, 150);
        assert_eq!(dekoder.dekodiraj(&kadar).map(|o| o.kod).as_deref(), Some("ART-00042"));
        let kadar = nacrtaj("ART-00042", BarcodeFormat::QR_CODE, 200, 200);
        assert_eq!(dekoder.dekodiraj(&kadar).map(|o| o.kod).as_deref(), Some("ART-00042"));
    }

    #[test]
    fn cita_uspravan_barkod() {
        // Telefon u portretu, a barkod na kutiji stoji uspravno
        let kadar = nacrtaj("4006381333931", BarcodeFormat::EAN_13, 400, 150).rotiraj(90);
        let ocitano = Dekoder::new().dekodiraj(&kadar).expect("uspravan EAN-13 nije pročitan");
        assert_eq!(ocitano.kod, "4006381333931");
    }

    #[test]
    fn prazan_kadar_nema_barkod() {
        let kadar = SiviKadar { sirina: 320, visina: 240, pikseli: vec![200; 320 * 240] };
        assert_eq!(Dekoder::new().dekodiraj(&kadar), None);
    }

    fn ms(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    #[test]
    fn filter_prijavljuje_kod_tek_posle_potvrde() {
        let mut filter = FilterPonavljanja::new(Duration::from_millis(1500), 3);
        let t = Instant::now();
        assert!(!filter.propusti("86042192", t));
        assert!(!filter.propusti("86042192", ms(t, 50)));
        assert!(filter.propusti("86042192", ms(t, 100)));
        assert!(!filter.propusti("86042192", ms(t, 150)));
    }

    #[test]
    fn filter_ne_prijavljuje_nasumicna_pogresna_citanja() {
        // Pravi slučaj sa telefona: EAN-8 ponekad pročitan kao UPC-E, svaki put drugačije
        let mut filter = FilterPonavljanja::new(Duration::from_millis(1500), 3);
        let t = Instant::now();
        for (i, kod) in ["11989554", "86042192", "14073902", "86042192", "11989554"].iter().enumerate() {
            assert!(!filter.propusti(kod, ms(t, i as u64 * 50)), "{kod} ne sme biti prijavljen");
        }
    }

    #[test]
    fn pogresno_citanje_izmedju_ne_izaziva_dupli_prijavu() {
        let mut filter = FilterPonavljanja::new(Duration::from_millis(1500), 2);
        let t = Instant::now();
        assert!(!filter.propusti("86042192", t));
        assert!(filter.propusti("86042192", ms(t, 50)));
        assert!(!filter.propusti("11989554", ms(t, 100)));
        assert!(!filter.propusti("86042192", ms(t, 150)));
        assert!(!filter.propusti("86042192", ms(t, 200)));
    }

    #[test]
    fn filter_prijavljuje_isti_kod_samo_jednom_dok_je_u_kadru() {
        let mut filter = FilterPonavljanja::new(Duration::from_millis(1500), 1);
        let t = Instant::now();
        assert!(filter.propusti("123", t));
        assert!(!filter.propusti("123", t + Duration::from_millis(500)));
        // I dalje u kadru - pauza se meri od poslednjeg viđenja, pa se ne prijavljuje ponovo
        assert!(!filter.propusti("123", t + Duration::from_millis(1800)));
    }

    #[test]
    fn filter_ponovo_prijavljuje_kod_posle_pauze_i_odmah_prijavljuje_drugi_kod() {
        let mut filter = FilterPonavljanja::new(Duration::from_millis(1500), 1);
        let t = Instant::now();
        assert!(filter.propusti("123", t));
        assert!(filter.propusti("456", t + Duration::from_millis(100)));
        assert!(filter.propusti("123", t + Duration::from_millis(200)));
        assert!(filter.propusti("123", t + Duration::from_millis(2000)));
    }
}
