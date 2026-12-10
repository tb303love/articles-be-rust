use crate::barcode::DecodedBarcode;

const POTREBNA_UZASTOPNA_POKLAPANJA: u8 = 3;

#[derive(Default)]
pub(super) struct ScanConfirmation {
    poslednji_kandidat: Option<DecodedBarcode>,
    uzastopna_poklapanja: u8,
}

impl ScanConfirmation {
    pub(super) fn observe(&mut self, kandidat: Option<DecodedBarcode>) -> Option<DecodedBarcode> {
        let Some(kandidat) = kandidat else {
            self.reset();
            return None;
        };

        if self.poslednji_kandidat.as_ref() == Some(&kandidat) {
            self.uzastopna_poklapanja = self.uzastopna_poklapanja.saturating_add(1);
        } else {
            self.poslednji_kandidat = Some(kandidat.clone());
            self.uzastopna_poklapanja = 1;
        }

        if self.uzastopna_poklapanja < POTREBNA_UZASTOPNA_POKLAPANJA {
            return None;
        }

        self.reset();
        Some(kandidat)
    }

    fn reset(&mut self) {
        self.poslednji_kandidat = None;
        self.uzastopna_poklapanja = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::ScanConfirmation;
    use crate::barcode::DecodedBarcode;
    use rxing::BarcodeFormat;

    fn kandidat(text: &str) -> DecodedBarcode {
        DecodedBarcode {
            text: text.into(),
            format: BarcodeFormat::EAN_13,
        }
    }

    #[test]
    fn prihvata_isti_barkod_tek_posle_tri_uzastopna_ocitavanja() {
        let mut potvrda = ScanConfirmation::default();

        assert_eq!(potvrda.observe(Some(kandidat("4006381333931"))), None);
        assert_eq!(potvrda.observe(Some(kandidat("4006381333931"))), None);
        assert_eq!(
            potvrda.observe(Some(kandidat("4006381333931"))),
            Some(kandidat("4006381333931"))
        );
    }

    #[test]
    fn druga_vrednost_ili_prazan_pokusaj_resetuju_potvrdu() {
        let mut potvrda = ScanConfirmation::default();

        assert_eq!(potvrda.observe(Some(kandidat("4006381333931"))), None);
        assert_eq!(potvrda.observe(Some(kandidat("4006381333932"))), None);
        assert_eq!(potvrda.observe(Some(kandidat("4006381333931"))), None);
        assert_eq!(potvrda.observe(None), None);
        assert_eq!(potvrda.observe(Some(kandidat("4006381333931"))), None);
        assert_eq!(potvrda.observe(Some(kandidat("4006381333931"))), None);
        assert_eq!(
            potvrda.observe(Some(kandidat("4006381333931"))),
            Some(kandidat("4006381333931"))
        );
    }
}
