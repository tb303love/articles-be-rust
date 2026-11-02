//! Kalendarski datum za rok trajanja (bez `chrono`-a - treba nam samo ovo malo).
//! Ne zavisi od Androida, pa se testira i na Windowsu.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MESECI: [&str; 12] = [
    "Januar", "Februar", "Mart", "April", "Maj", "Jun",
    "Jul", "Avgust", "Septembar", "Oktobar", "Novembar", "Decembar",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Datum {
    pub godina: i32,
    /// 1-12
    pub mesec: u32,
    /// 1-31
    pub dan: u32,
}

impl Datum {
    /// `None` ako takav dan ne postoji (npr. 30. februar)
    pub fn new(godina: i32, mesec: u32, dan: u32) -> Option<Self> {
        ((1..=12).contains(&mesec) && (1..=dana_u_mesecu(godina, mesec)).contains(&dan))
            .then_some(Self { godina, mesec, dan })
    }

    /// Današnji datum po UTC-u. Od ponoći do 1-2h po našem vremenu kasni dan,
    /// što za izbor roka trajanja ne smeta.
    pub fn danas() -> Self {
        let sekunde = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Self::iz_dana(i64::try_from(sekunde / 86_400).unwrap_or(0))
    }

    /// Datum iz broja dana od 1.1.1970. (algoritam H. Hinnant-a, "civil_from_days")
    fn iz_dana(dani: i64) -> Self {
        let z = dani + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let dan = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let mesec = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let godina = (yoe + era * 400 + i64::from(mesec <= 2)) as i32;
        Self { godina, mesec, dan }
    }

    /// Broj dana od 1.1.1970. (algoritam H. Hinnant-a, "days_from_civil")
    fn u_dane(self) -> i64 {
        let godina = i64::from(self.godina) - i64::from(self.mesec <= 2);
        let era = godina.div_euclid(400);
        let yoe = godina - era * 400;
        let mesec = i64::from(self.mesec);
        let doy = (153 * (if mesec > 2 { mesec - 3 } else { mesec + 9 }) + 2) / 5 + i64::from(self.dan) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// 0 = ponedeljak ... 6 = nedelja
    pub fn dan_u_nedelji(self) -> u32 {
        // 1.1.1970. je bio četvrtak
        (self.u_dane() + 3).rem_euclid(7) as u32
    }
}

/// Za slanje serveru (`shared::StockReceiptRequest`)
impl From<Datum> for shared::NaiveDate {
    fn from(d: Datum) -> Self {
        // `Datum::new` i kalendar daju samo dane koji postoje
        Self::from_ymd_opt(d.godina, d.mesec, d.dan).expect("Datum je uvek postojeći dan")
    }
}

/// Prikaz kako se piše kod nas: "15.03.2027."
impl fmt::Display for Datum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}.{:02}.{}.", self.dan, self.mesec, self.godina)
    }
}

pub fn prestupna(godina: i32) -> bool {
    godina % 4 == 0 && (godina % 100 != 0 || godina % 400 == 0)
}

pub fn dana_u_mesecu(godina: i32, mesec: u32) -> u32 {
    match mesec {
        2 if prestupna(godina) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Mesec prikazan u kalendaru
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mesec {
    pub godina: i32,
    /// 1-12
    pub mesec: u32,
}

impl Mesec {
    pub fn od(datum: Datum) -> Self {
        Self { godina: datum.godina, mesec: datum.mesec }
    }

    /// Pomera za `meseci` (može i unazad)
    pub fn pomeri(self, meseci: i32) -> Self {
        let ukupno = self.godina * 12 + self.mesec as i32 - 1 + meseci;
        Self { godina: ukupno.div_euclid(12), mesec: ukupno.rem_euclid(12) as u32 + 1 }
    }

    pub fn broj_dana(self) -> u32 {
        dana_u_mesecu(self.godina, self.mesec)
    }

    /// Koliko praznih polja ide pre 1. u mesecu (nedelja počinje ponedeljkom)
    pub fn pomak_prvog(self) -> u32 {
        Datum { godina: self.godina, mesec: self.mesec, dan: 1 }.dan_u_nedelji()
    }

    pub fn dan(self, dan: u32) -> Option<Datum> {
        Datum::new(self.godina, self.mesec, dan)
    }

    pub fn naziv(self) -> String {
        format!("{} {}.", MESECI[self.mesec as usize - 1], self.godina)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dani_od_epohe_tamo_i_nazad() {
        for dani in [-800_000, -1, 0, 1, 10_957, 19_723, 20_759, 2_932_896] {
            assert_eq!(Datum::iz_dana(dani).u_dane(), dani, "dan {dani}");
        }
        assert_eq!(Datum::iz_dana(0), Datum { godina: 1970, mesec: 1, dan: 1 });
        assert_eq!(Datum::iz_dana(19_723), Datum { godina: 2024, mesec: 1, dan: 1 });
    }

    #[test]
    fn dan_u_nedelji() {
        // 2. novembar 2026. je ponedeljak, 1. mart 2025. subota, 29. februar 2024. četvrtak
        assert_eq!(Datum::new(2026, 11, 2).unwrap().dan_u_nedelji(), 0);
        assert_eq!(Datum::new(2025, 3, 1).unwrap().dan_u_nedelji(), 5);
        assert_eq!(Datum::new(2024, 2, 29).unwrap().dan_u_nedelji(), 3);
    }

    #[test]
    fn odbija_nepostojece_dane() {
        assert!(Datum::new(2025, 2, 29).is_none());
        assert!(Datum::new(2024, 2, 29).is_some());
        assert!(Datum::new(1900, 2, 29).is_none());
        assert!(Datum::new(2000, 2, 29).is_some());
        assert!(Datum::new(2025, 4, 31).is_none());
        assert!(Datum::new(2025, 13, 1).is_none());
        assert!(Datum::new(2025, 1, 0).is_none());
    }

    #[test]
    fn pomeranje_meseca_preko_granice_godine() {
        let dec = Mesec { godina: 2026, mesec: 12 };
        assert_eq!(dec.pomeri(1), Mesec { godina: 2027, mesec: 1 });
        assert_eq!(dec.pomeri(-12), Mesec { godina: 2025, mesec: 12 });
        assert_eq!(Mesec { godina: 2027, mesec: 1 }.pomeri(-1), dec);
        assert_eq!(dec.pomeri(14), Mesec { godina: 2028, mesec: 2 });
    }

    #[test]
    fn prikaz_i_pretvaranje_za_server() {
        let d = Datum::new(2027, 3, 5).unwrap();
        assert_eq!(d.to_string(), "05.03.2027.");
        assert_eq!(shared::NaiveDate::from(d), shared::NaiveDate::from_ymd_opt(2027, 3, 5).unwrap());
        let prestupni = Datum::new(2024, 2, 29).unwrap();
        assert_eq!(shared::NaiveDate::from(prestupni).to_string(), "2024-02-29");
        assert_eq!(Mesec::od(d).naziv(), "Mart 2027.");
    }

    #[test]
    fn pomak_prvog_dana() {
        // Novembar 2026. počinje nedeljom - 6 praznih polja
        assert_eq!(Mesec { godina: 2026, mesec: 11 }.pomak_prvog(), 6);
        assert_eq!(Mesec { godina: 2026, mesec: 6 }.pomak_prvog(), 0);
    }
}
