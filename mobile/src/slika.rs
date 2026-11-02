//! Obrada sirovih kadrova kamere. Ne zavisi od Androida, pa se testira i na Windowsu.

/// Sivi kadar (samo osvetljenost, tj. Y ravan) - dovoljan i za dekodiranje i za pregled na ekranu
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiviKadar {
    pub sirina: usize,
    pub visina: usize,
    pub pikseli: Vec<u8>,
}

impl SiviKadar {
    /// Kopira Y ravan bez dopune na kraju svakog reda (`korak_reda` je često veći od širine).
    /// Poslednji red u baferu kamere sme biti kraći od `korak_reda`.
    pub fn iz_ravni(ravan: &[u8], sirina: usize, visina: usize, korak_reda: usize) -> Option<Self> {
        if sirina == 0 || visina == 0 || korak_reda < sirina {
            return None;
        }
        let mut pikseli = Vec::with_capacity(sirina * visina);
        for red in 0..visina {
            let pocetak = red * korak_reda;
            pikseli.extend_from_slice(ravan.get(pocetak..pocetak + sirina)?);
        }
        Some(Self { sirina, visina, pikseli })
    }

    /// Rotira u smeru kazaljke na satu za 0, 90, 180 ili 270 stepeni (orijentacija senzora kamere)
    pub fn rotiraj(self, stepeni: i32) -> Self {
        let (w, h) = (self.sirina, self.visina);
        let izvor = &self.pikseli;
        match stepeni.rem_euclid(360) {
            90 => {
                let mut pikseli = vec![0; w * h];
                for y in 0..h {
                    for x in 0..w {
                        pikseli[x * h + (h - 1 - y)] = izvor[y * w + x];
                    }
                }
                Self { sirina: h, visina: w, pikseli }
            }
            180 => {
                let mut pikseli = self.pikseli;
                pikseli.reverse();
                Self { sirina: w, visina: h, pikseli }
            }
            270 => {
                let mut pikseli = vec![0; w * h];
                for y in 0..h {
                    for x in 0..w {
                        pikseli[(w - 1 - x) * h + y] = izvor[y * w + x];
                    }
                }
                Self { sirina: h, visina: w, pikseli }
            }
            _ => self,
        }
    }

    /// Umanjuje celobrojnim faktorom (uzima svaki n-ti piksel) - za pregled na ekranu
    pub fn umanji(&self, faktor: usize) -> Self {
        let faktor = faktor.max(1);
        let sirina = self.sirina / faktor;
        let visina = self.visina / faktor;
        let mut pikseli = Vec::with_capacity(sirina * visina);
        for y in 0..visina {
            let red = y * faktor * self.sirina;
            pikseli.extend((0..sirina).map(|x| self.pikseli[red + x * faktor]));
        }
        Self { sirina, visina, pikseli }
    }
}

/// Kamera nudi samo određene veličine kadra - biramo onu najbližu željenoj po broju piksela
pub fn izaberi_velicinu(ponudjene: &[(i32, i32)], zeljena: (i32, i32)) -> Option<(i32, i32)> {
    let zeljeno_piksela = i64::from(zeljena.0) * i64::from(zeljena.1);
    ponudjene
        .iter()
        .copied()
        .min_by_key(|&(w, h)| (i64::from(w) * i64::from(h) - zeljeno_piksela).abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3x2 kadar:
    /// 1 2 3
    /// 4 5 6
    fn mali_kadar() -> SiviKadar {
        SiviKadar { sirina: 3, visina: 2, pikseli: vec![1, 2, 3, 4, 5, 6] }
    }

    #[test]
    fn iz_ravni_preskace_dopunu_reda_i_prihvata_kraci_poslednji_red() {
        // korak reda 4: na kraju prvog reda je jedan bajt dopune (9), poslednji red nema dopunu
        let ravan = [1, 2, 3, 9, 4, 5, 6];
        assert_eq!(SiviKadar::iz_ravni(&ravan, 3, 2, 4), Some(mali_kadar()));
    }

    #[test]
    fn iz_ravni_odbija_premali_bafer() {
        assert_eq!(SiviKadar::iz_ravni(&[1, 2, 3, 9, 4, 5], 3, 2, 4), None);
        assert_eq!(SiviKadar::iz_ravni(&[1, 2, 3], 3, 1, 2), None);
    }

    #[test]
    fn rotiraj_90_stepeni() {
        // 4 1
        // 5 2
        // 6 3
        let r = mali_kadar().rotiraj(90);
        assert_eq!((r.sirina, r.visina), (2, 3));
        assert_eq!(r.pikseli, vec![4, 1, 5, 2, 6, 3]);
    }

    #[test]
    fn rotiraj_180_i_270_stepeni() {
        assert_eq!(mali_kadar().rotiraj(180).pikseli, vec![6, 5, 4, 3, 2, 1]);
        // 3 6
        // 2 5
        // 1 4
        let r = mali_kadar().rotiraj(270);
        assert_eq!((r.sirina, r.visina), (2, 3));
        assert_eq!(r.pikseli, vec![3, 6, 2, 5, 1, 4]);
    }

    #[test]
    fn cetiri_rotacije_od_90_vracaju_original() {
        let r = mali_kadar().rotiraj(90).rotiraj(90).rotiraj(90).rotiraj(90);
        assert_eq!(r, mali_kadar());
    }

    #[test]
    fn umanji_uzima_svaki_drugi_piksel() {
        let kadar = SiviKadar { sirina: 4, visina: 2, pikseli: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        let u = kadar.umanji(2);
        assert_eq!((u.sirina, u.visina), (2, 1));
        assert_eq!(u.pikseli, vec![1, 3]);
    }

    #[test]
    fn izaberi_velicinu_najblizu_zeljenoj() {
        let ponudjene = [(1920, 1080), (1280, 720), (640, 480)];
        assert_eq!(izaberi_velicinu(&ponudjene, (1280, 720)), Some((1280, 720)));
        assert_eq!(izaberi_velicinu(&[(1920, 1080), (640, 480)], (1280, 720)), Some((640, 480)));
        assert_eq!(izaberi_velicinu(&[], (1280, 720)), None);
    }
}
