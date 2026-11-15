//! Bezbedni omotači oko NDK Camera2 API-ja - sav `unsafe` za kameru je ovde.
//!
//! Svaki NDK objekat ima svoj tip koji ga oslobađa u `Drop`-u, pa nema null pokazivača
//! ni ručnog čišćenja kad otvaranje pukne na pola. `kamera.rs` koristi samo javni API
//! ovog modula: `Menadzer`, `Metapodaci` i `Snimanje`.

use ndk::native_window::NativeWindow;
use ndk_sys as ffi;
use std::{
    ffi::{c_int, c_void, CStr, CString},
    mem::MaybeUninit,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, Ordering},
};

// ndk-sys ima deklaracije Camera2 funkcija, ali ne linkuje biblioteku u kojoj su
#[link(name = "camera2ndk")]
extern "C" {}

/// NDK objekat koji se u `Drop`-u oslobađa datom funkcijom
macro_rules! omotac {
    ($(#[$atr:meta])* $vis:vis $ime:ident($tip:ty), $oslobodi:path) => {
        $(#[$atr])*
        $vis struct $ime(NonNull<$tip>);

        impl Drop for $ime {
            fn drop(&mut self) {
                // SAFETY: pokazivač je dobio NDK pri pravljenju i oslobađa se samo ovde, jednom
                unsafe { $oslobodi(self.0.as_ptr()) };
            }
        }
    };
}

omotac!(
    /// Ulaz u Camera2 - lista kamera, njihove karakteristike i otvaranje
    pub Menadzer(ffi::ACameraManager),
    ffi::ACameraManager_delete
);
omotac!(
    /// Karakteristike jedne kamere
    pub Metapodaci(ffi::ACameraMetadata),
    ffi::ACameraMetadata_free
);
omotac!(Uredjaj(ffi::ACameraDevice), ffi::ACameraDevice_close);
omotac!(Zahtev(ffi::ACaptureRequest), ffi::ACaptureRequest_free);
omotac!(
    CiljZahteva(ffi::ACameraOutputTarget),
    ffi::ACameraOutputTarget_free
);
omotac!(
    IzlazSesije(ffi::ACaptureSessionOutput),
    ffi::ACaptureSessionOutput_free
);
omotac!(
    Kontejner(ffi::ACaptureSessionOutputContainer),
    ffi::ACaptureSessionOutputContainer_free
);

struct Sesija(NonNull<ffi::ACameraCaptureSession>);

impl Drop for Sesija {
    fn drop(&mut self) {
        // SAFETY: sesiju je napravio NDK i zatvara se samo ovde, jednom
        unsafe {
            ffi::ACameraCaptureSession_stopRepeating(self.0.as_ptr());
            ffi::ACameraCaptureSession_close(self.0.as_ptr());
        }
    }
}

impl Menadzer {
    pub fn novi() -> Result<Self, String> {
        // SAFETY: funkcija nema preduslove, a rezultat se proverava na null
        let menadzer = unsafe { ffi::ACameraManager_create() };
        NonNull::new(menadzer)
            .map(Self)
            .ok_or_else(|| "Kamera nije dostupna (ACameraManager).".into())
    }

    /// ID-jevi svih kamera na telefonu
    pub fn kamere(&self) -> Result<Vec<CString>, String> {
        let lista = napravi("lista kamera", |p| {
            // SAFETY: menadžer je živ
            unsafe { ffi::ACameraManager_getCameraIdList(self.0.as_ptr(), p) }
        })?;
        // SAFETY: NDK je vratio listu sa `numCameras` ispravnih C stringova.
        // Kopiraju se pre nego što se lista obriše.
        let ids = unsafe {
            let lista = lista.as_ref();
            niz(
                lista.cameraIds,
                u32::try_from(lista.numCameras).unwrap_or(0),
            )
            .iter()
            .map(|&id| CStr::from_ptr(id).to_owned())
            .collect()
        };
        // SAFETY: lista je dobijena od `getCameraIdList` i briše se tačno jednom
        unsafe { ffi::ACameraManager_deleteCameraIdList(lista.as_ptr()) };
        Ok(ids)
    }

    pub fn karakteristike(&self, id: &CStr) -> Result<Metapodaci, String> {
        napravi("karakteristike kamere", |p| {
            // SAFETY: menadžer je živ, `id` je ispravan C string
            unsafe { ffi::ACameraManager_getCameraCharacteristics(self.0.as_ptr(), id.as_ptr(), p) }
        })
        .map(Metapodaci)
    }
}

impl Metapodaci {
    /// Vrednost oznake tipa `u8`; `None` ako kamera nema oznaku ili je drugog tipa
    pub fn u8(&self, oznaka: ffi::acamera_metadata_tag) -> Option<&[u8]> {
        let ulaz = self.ulaz(oznaka, ffi::ACAMERA_TYPE_BYTE)?;
        // SAFETY: tip je proveren, a podaci žive koliko i metapodaci (vezano za `&self`)
        Some(unsafe { niz(ulaz.data.u8_, ulaz.count) })
    }

    /// Vrednost oznake tipa `i32`; `None` ako kamera nema oznaku ili je drugog tipa
    pub fn i32(&self, oznaka: ffi::acamera_metadata_tag) -> Option<&[i32]> {
        let ulaz = self.ulaz(oznaka, ffi::ACAMERA_TYPE_INT32)?;
        // SAFETY: tip je proveren, a podaci žive koliko i metapodaci (vezano za `&self`)
        Some(unsafe { niz(ulaz.data.i32_, ulaz.count) })
    }

    fn ulaz(
        &self,
        oznaka: ffi::acamera_metadata_tag,
        tip: u32,
    ) -> Option<ffi::ACameraMetadata_const_entry> {
        let mut ulaz = MaybeUninit::uninit();
        // SAFETY: metapodaci su živi, `ulaz` je mesto za upis jedne strukture
        let status = unsafe {
            ffi::ACameraMetadata_getConstEntry(self.0.as_ptr(), oznaka.0, ulaz.as_mut_ptr())
        };
        if status != ffi::camera_status_t::ACAMERA_OK {
            return None;
        }
        // SAFETY: NDK je popunio strukturu jer je vratio ACAMERA_OK
        let ulaz = unsafe { ulaz.assume_init() };
        (u32::from(ulaz.type_) == tip).then_some(ulaz)
    }
}

/// Otvorena kamera koja neprekidno šalje kadrove u zadati prozor (npr. od `AImageReader`-a).
/// Gasi se kad se odbaci; polja se gase redom kojim su navedena, tj. obrnuto od pravljenja.
pub struct Snimanje {
    _sesija: Sesija,
    _kontejner: Kontejner,
    _izlaz: IzlazSesije,
    _cilj: CiljZahteva,
    _zahtev: Zahtev,
    _uredjaj: Uredjaj,
    _menadzer: Menadzer,
    /// Površina u koju kamera piše - mora da živi dok god sesija radi
    _prozor: NativeWindow,
}

impl Snimanje {
    /// `prekinuta` se postavlja kad kamera bude isključena (druga aplikacija ju je uzela) ili
    /// javi grešku. Mora biti statička, jer NDK može da pozove povratni poziv i posle gašenja.
    pub fn pokreni(
        menadzer: Menadzer,
        id: &CStr,
        prozor: NativeWindow,
        prekinuta: &'static AtomicBool,
    ) -> Result<Self, String> {
        let ptr_prozora = prozor.ptr().as_ptr();

        // NDK kopira strukture sa povratnim pozivima, pa smeju biti lokalne
        let mut povratni_uredjaj = ffi::ACameraDevice_StateCallbacks {
            context: prekinuta as *const AtomicBool as *mut c_void,
            onDisconnected: Some(uredjaj_iskljucen),
            onError: Some(greska_uredjaja),
        };
        let uredjaj = Uredjaj(napravi("otvaranje kamere", |p| {
            // SAFETY: menadžer je živ, `id` je C string, a kontekst je `&'static`,
            // pa važi i ako NDK pozove povratni poziv posle gašenja
            unsafe {
                ffi::ACameraManager_openCamera(
                    menadzer.0.as_ptr(),
                    id.as_ptr(),
                    &mut povratni_uredjaj,
                    p,
                )
            }
        })?);

        let zahtev = Zahtev(napravi("zahtev za snimanje", |p| {
            // SAFETY: uređaj je živ
            unsafe {
                ffi::ACameraDevice_createCaptureRequest(
                    uredjaj.0.as_ptr(),
                    ffi::ACameraDevice_request_template::TEMPLATE_PREVIEW,
                    p,
                )
            }
        })?);
        let cilj = CiljZahteva(napravi("izlaz zahteva", |p| {
            // SAFETY: prozor je živ - čuva ga `Snimanje`
            unsafe { ffi::ACameraOutputTarget_create(ptr_prozora, p) }
        })?);
        // SAFETY: zahtev i cilj su živi
        proveri(
            unsafe { ffi::ACaptureRequest_addTarget(zahtev.0.as_ptr(), cilj.0.as_ptr()) },
            "izlaz zahteva",
        )?;

        // Neprekidno izoštravanje - bez njega barkod iz blizine ostaje mutan.
        // Nije kritično ako kamera ne podržava (fiksni fokus), pa se greška samo loguje.
        let fokus = ffi::acamera_metadata_enum_acamera_control_af_mode::ACAMERA_CONTROL_AF_MODE_CONTINUOUS_PICTURE.0 as u8;
        // SAFETY: zahtev je živ, a `fokus` je jedna vrednost kako i kaže `count` = 1
        let status = unsafe {
            ffi::ACaptureRequest_setEntry_u8(
                zahtev.0.as_ptr(),
                ffi::acamera_metadata_tag::ACAMERA_CONTROL_AF_MODE.0,
                1,
                &fokus,
            )
        };
        if status != ffi::camera_status_t::ACAMERA_OK {
            log::warn!("Kamera ne podržava neprekidno izoštravanje: {}", status.0);
        }

        let izlaz = IzlazSesije(napravi("sesija", |p| {
            // SAFETY: prozor je živ - čuva ga `Snimanje`
            unsafe { ffi::ACaptureSessionOutput_create(ptr_prozora, p) }
        })?);
        let kontejner = Kontejner(napravi("sesija", |p| {
            // SAFETY: funkcija samo upisuje novi kontejner u `p`
            unsafe { ffi::ACaptureSessionOutputContainer_create(p) }
        })?);
        // SAFETY: kontejner i izlaz su živi
        proveri(
            unsafe {
                ffi::ACaptureSessionOutputContainer_add(kontejner.0.as_ptr(), izlaz.0.as_ptr())
            },
            "sesija",
        )?;

        let povratni_sesija = ffi::ACameraCaptureSession_stateCallbacks {
            context: ptr::null_mut(),
            onClosed: Some(sesija_bez_akcije),
            onReady: Some(sesija_bez_akcije),
            onActive: Some(sesija_bez_akcije),
        };
        let sesija = Sesija(napravi("pokretanje sesije", |p| {
            // SAFETY: uređaj i kontejner su živi
            unsafe {
                ffi::ACameraDevice_createCaptureSession(
                    uredjaj.0.as_ptr(),
                    kontejner.0.as_ptr(),
                    &povratni_sesija,
                    p,
                )
            }
        })?);
        let mut zahtevi = [zahtev.0.as_ptr()];
        // SAFETY: sesija i zahtev su živi, niz ima tačno jedan zahtev
        let status = unsafe {
            ffi::ACameraCaptureSession_setRepeatingRequest(
                sesija.0.as_ptr(),
                ptr::null_mut(),
                1,
                zahtevi.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        proveri(status, "pokretanje snimanja")?;

        Ok(Self {
            _sesija: sesija,
            _kontejner: kontejner,
            _izlaz: izlaz,
            _cilj: cilj,
            _zahtev: zahtev,
            _uredjaj: uredjaj,
            _menadzer: menadzer,
            _prozor: prozor,
        })
    }
}

/// Pravi NDK objekat preko izlaznog parametra i proverava da nije null
fn napravi<T>(
    korak: &str,
    f: impl FnOnce(&mut *mut T) -> ffi::camera_status_t,
) -> Result<NonNull<T>, String> {
    let mut objekat = ptr::null_mut();
    proveri(f(&mut objekat), korak)?;
    NonNull::new(objekat).ok_or_else(|| format!("Kamera: {korak} nije uspelo (prazan rezultat)."))
}

fn proveri(status: ffi::camera_status_t, korak: &str) -> Result<(), String> {
    if status == ffi::camera_status_t::ACAMERA_OK {
        Ok(())
    } else {
        Err(format!(
            "Kamera: {korak} nije uspelo (status {}).",
            status.0
        ))
    }
}

/// # Safety
/// Ako `broj` nije 0, `podaci` mora da pokazuje na `broj` ispravnih elemenata koji žive bar `'a`.
unsafe fn niz<'a, T>(podaci: *const T, broj: u32) -> &'a [T] {
    if broj == 0 || podaci.is_null() {
        &[]
    } else {
        // SAFETY: obezbeđuje pozivalac
        unsafe { std::slice::from_raw_parts(podaci, broj as usize) }
    }
}

/// # Safety
/// `kontekst` mora biti `&'static AtomicBool` - jedini kontekst koji `Snimanje::pokreni` daje NDK-u.
unsafe fn oznaci_prekid(kontekst: *mut c_void) {
    // SAFETY: obezbeđuje pozivalac
    let prekinuta = unsafe { &*kontekst.cast::<AtomicBool>() };
    prekinuta.store(true, Ordering::Relaxed);
}

unsafe extern "C" fn uredjaj_iskljucen(kontekst: *mut c_void, _uredjaj: *mut ffi::ACameraDevice) {
    log::warn!("Kamera isključena");
    // SAFETY: NDK prosleđuje kontekst iz `ACameraDevice_StateCallbacks`
    unsafe { oznaci_prekid(kontekst) };
}

unsafe extern "C" fn greska_uredjaja(
    kontekst: *mut c_void,
    _uredjaj: *mut ffi::ACameraDevice,
    greska: c_int,
) {
    log::error!("Greška kamere: {greska}");
    // SAFETY: NDK prosleđuje kontekst iz `ACameraDevice_StateCallbacks`
    unsafe { oznaci_prekid(kontekst) };
}

extern "C" fn sesija_bez_akcije(_kontekst: *mut c_void, _sesija: *mut ffi::ACameraCaptureSession) {}
