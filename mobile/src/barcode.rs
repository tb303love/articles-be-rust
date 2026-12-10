use std::collections::HashSet;

use rxing::{
    common::HybridBinarizer, BarcodeFormat, BinaryBitmap, DecodeHints, Luma8LuminanceSource,
    MultiFormatReader, Reader,
};
use shared::is_gs1_element_string;
use slint::{Rgb8Pixel, SharedPixelBuffer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedBarcode {
    pub text: String,
    pub format: BarcodeFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarcodeClassification {
    pub name: &'static str,
    pub guidance: &'static str,
}

pub fn klasifikuj_barkod(format: BarcodeFormat, text: &str) -> BarcodeClassification {
    if matches!(format, BarcodeFormat::QR_CODE | BarcodeFormat::DATA_MATRIX)
        && is_gs1_digital_link(text)
    {
        return BarcodeClassification {
            name: if format == BarcodeFormat::QR_CODE {
                "GS1 Digital Link (QR)"
            } else {
                "GS1 Digital Link (Data Matrix)"
            },
            guidance: "Očitana je GS1 Digital Link URI putanja. Proverite da li GTIN u putanji odgovara proizvodu.",
        };
    }

    match format {
        BarcodeFormat::CODE_128 if is_gs1_element_string(text) => BarcodeClassification {
            name: "GS1-128",
            guidance: "Code 128 sa GS1 identifikatorom ili AI sadržajem. Proverite GTIN, količinu i lot ispod.",
        },
        BarcodeFormat::DATA_MATRIX if is_gs1_element_string(text) => BarcodeClassification {
            name: "GS1 DataMatrix",
            guidance: "Data Matrix sa GS1 identifikatorom ili AI sadržajem. Proverite očitane podatke ispod.",
        },
        BarcodeFormat::EAN_13 => BarcodeClassification {
            name: "EAN-13 (GTIN)",
            guidance: "Linearni EAN-13 identifikuje artikal; sam po sebi ne nosi lot, količinu ni rok.",
        },
        BarcodeFormat::EAN_8 => BarcodeClassification {
            name: "EAN-8 (GTIN)",
            guidance: "Linearni EAN-8 identifikuje artikal; sam po sebi ne nosi lot, količinu ni rok.",
        },
        BarcodeFormat::CODE_128 => BarcodeClassification {
            name: "Code 128 (GS1 nije potvrđen)",
            guidance: "Dekoder je prepoznao Code 128, ali sadržaj ne potvrđuje GS1 AI format.",
        },
        BarcodeFormat::DATA_MATRIX => BarcodeClassification {
            name: "Data Matrix (GS1 nije potvrđen)",
            guidance: "Dekoder je prepoznao Data Matrix, ali sadržaj ne potvrđuje GS1 AI format.",
        },
        BarcodeFormat::QR_CODE => BarcodeClassification {
            name: "QR Code (nije GS1 Digital Link)",
            guidance: "QR sadržaj nije prepoznat kao GS1 Digital Link URI.",
        },
        _ => BarcodeClassification {
            name: naziv_formata(format),
            guidance: "Format barkoda je prikazan radi testiranja; proverite da li odgovara oznaci na ambalaži.",
        },
    }
}

pub fn je_gs1_standard_za_prijem(
    format: BarcodeFormat,
    classification: BarcodeClassification,
) -> bool {
    matches!(format, BarcodeFormat::CODE_128 | BarcodeFormat::DATA_MATRIX)
        && matches!(
            classification.name,
            "GS1-128" | "GS1 DataMatrix" | "GS1 Digital Link (Data Matrix)"
        )
}

fn is_gs1_digital_link(text: &str) -> bool {
    let Some((_, path)) = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .and_then(|url| url.split_once('/'))
    else {
        return false;
    };
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let segments = path.split('/').collect::<Vec<_>>();
    segments
        .windows(2)
        .any(|pair| pair[0] == "01" && valid_gtin_14(pair[1]))
}

fn valid_gtin_14(gtin: &str) -> bool {
    if gtin.len() != 14 || !gtin.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }

    let sum: u32 = gtin
        .bytes()
        .rev()
        .skip(1)
        .enumerate()
        .map(|(index, digit)| u32::from(digit - b'0') * if index % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10 == u32::from(gtin.as_bytes()[13] - b'0')
}

const FORMAT_PRIORITIES: &[&[BarcodeFormat]] = &[
    &[
        BarcodeFormat::EAN_13,
        BarcodeFormat::EAN_8,
        BarcodeFormat::UPC_A,
        BarcodeFormat::UPC_E,
        BarcodeFormat::CODE_128,
    ],
    &[BarcodeFormat::DATA_MATRIX],
    &[BarcodeFormat::QR_CODE],
];

pub fn naziv_formata(format: BarcodeFormat) -> &'static str {
    match format {
        BarcodeFormat::EAN_13 => "EAN-13",
        BarcodeFormat::EAN_8 => "EAN-8",
        BarcodeFormat::UPC_A => "UPC-A",
        BarcodeFormat::UPC_E => "UPC-E",
        BarcodeFormat::CODE_128 => "Code 128",
        BarcodeFormat::DATA_MATRIX => "Data Matrix",
        BarcodeFormat::QR_CODE => "QR Code",
        _ => "Nepoznat format",
    }
}

pub fn tekst_za_dijagnostiku(text: &str) -> String {
    text.escape_debug().to_string()
}

pub(crate) fn rotiraj_y_kadar(
    y_plane: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    rotation_degrees: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    let width = width as usize;
    let height = height as usize;
    let rotation_degrees = rotation_degrees % 360;
    if width == 0 || height == 0 || stride < width || !rotation_degrees.is_multiple_of(90) {
        return None;
    }

    let required_len = (height - 1).checked_mul(stride)?.checked_add(width)?;
    if y_plane.len() < required_len {
        return None;
    }

    let (rotated_width, rotated_height) = match rotation_degrees {
        90 | 270 => (height, width),
        _ => (width, height),
    };
    let mut rotated = vec![0; rotated_width.checked_mul(rotated_height)?];
    for row in 0..height {
        for column in 0..width {
            let (rotated_x, rotated_y) = match rotation_degrees {
                0 => (column, row),
                90 => (height - 1 - row, column),
                180 => (width - 1 - column, height - 1 - row),
                270 => (row, width - 1 - column),
                _ => unreachable!(),
            };
            rotated[rotated_y * rotated_width + rotated_x] = y_plane[row * stride + column];
        }
    }

    Some((rotated, rotated_width as u32, rotated_height as u32))
}

/// Dekodira maloprodajne barkodove iz crno-belog (Y / Luma) bafera kamere
pub fn dekodiraj_barkod(
    luma_data: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    rotation_degrees: u32,
) -> Option<DecodedBarcode> {
    let (rotated_luma, rotated_width, rotated_height) =
        rotiraj_y_kadar(luma_data, width, height, stride, rotation_degrees)?;

    // Prosleđujemo rotiranu sliku u Luma8LuminanceSource.
    let source = Luma8LuminanceSource::new(rotated_luma, rotated_width, rotated_height).ok()?;
    let binarizer = HybridBinarizer::new(source);
    let mut bitmap = BinaryBitmap::new(binarizer);

    let mut hints = DecodeHints::default();
    hints.TryHarder = Some(true);

    let mut reader = MultiFormatReader::default();
    for priority_group in FORMAT_PRIORITIES {
        hints.PossibleFormats = Some(priority_group.iter().copied().collect::<HashSet<_>>());
        if let Ok(result) = reader.decode_with_hints(&mut bitmap, &hints) {
            return Some(DecodedBarcode {
                text: result.getText().to_string(),
                format: *result.getBarcodeFormat(),
            });
        }
    }
    None
}

/// Konvertuje Y kanal u RGB bafer za prikaz u Slint Image komponenti
pub fn y_u_slint_sliku(
    y_plane: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    rotation_degrees: u32,
) -> SharedPixelBuffer<Rgb8Pixel> {
    let (rotated_luma, rotated_width, rotated_height) =
        rotiraj_y_kadar(y_plane, width, height, stride, rotation_degrees)
            .expect("neispravan Y kanal ili ugao rotacije kamere");
    let mut pixel_buffer = SharedPixelBuffer::<Rgb8Pixel>::new(rotated_width, rotated_height);
    let dst = pixel_buffer.make_mut_slice();

    for (pixel, y) in dst.iter_mut().zip(rotated_luma) {
        *pixel = Rgb8Pixel { r: y, g: y, b: y };
    }
    pixel_buffer
}

#[cfg(test)]
mod tests {
    use super::{
        je_gs1_standard_za_prijem, klasifikuj_barkod, naziv_formata, rotiraj_y_kadar,
        tekst_za_dijagnostiku, DecodedBarcode, FORMAT_PRIORITIES,
    };
    use rxing::BarcodeFormat;

    fn dekodiraj_po_prioritetu<T>(
        mut dekodiraj_grupu: impl FnMut(&[BarcodeFormat]) -> Option<T>,
    ) -> Option<T> {
        FORMAT_PRIORITIES
            .iter()
            .find_map(|grupa| dekodiraj_grupu(grupa))
    }

    #[test]
    fn prefers_retail_linear_barcode_before_2d_codes() {
        let scan = dekodiraj_po_prioritetu(|formats| {
            if formats.contains(&BarcodeFormat::EAN_13) {
                None
            } else if formats.contains(&BarcodeFormat::DATA_MATRIX) {
                Some(DecodedBarcode {
                    text: "GS1 item".to_string(),
                    format: BarcodeFormat::DATA_MATRIX,
                })
            } else {
                Some(DecodedBarcode {
                    text: "product QR".to_string(),
                    format: BarcodeFormat::QR_CODE,
                })
            }
        })
        .unwrap();

        assert_eq!(scan.format, BarcodeFormat::DATA_MATRIX);
        assert_eq!(scan.text, "GS1 item");
    }

    #[test]
    fn displays_barcode_format_and_escapes_control_characters() {
        assert_eq!(naziv_formata(BarcodeFormat::EAN_13), "EAN-13");
        assert_eq!(
            tekst_za_dijagnostiku("010123\u{1d}17270101"),
            "010123\\u{1d}17270101"
        );
    }

    #[test]
    fn classifies_gs1_formats_and_retail_gtins_for_test_ui() {
        assert_eq!(
            klasifikuj_barkod(BarcodeFormat::CODE_128, "]C10101234567890128").name,
            "GS1-128"
        );
        assert_eq!(
            klasifikuj_barkod(BarcodeFormat::DATA_MATRIX, "]d20101234567890128").name,
            "GS1 DataMatrix"
        );
        assert_eq!(
            klasifikuj_barkod(
                BarcodeFormat::QR_CODE,
                "https://id.gs1.org/01/01234567890128"
            )
            .name,
            "GS1 Digital Link (QR)"
        );
        assert_eq!(
            klasifikuj_barkod(BarcodeFormat::EAN_13, "4006381333931").name,
            "EAN-13 (GTIN)"
        );
        assert_eq!(
            klasifikuj_barkod(BarcodeFormat::EAN_8, "96385074").name,
            "EAN-8 (GTIN)"
        );
        assert_eq!(
            klasifikuj_barkod(BarcodeFormat::CODE_128, "plain code 128").name,
            "Code 128 (GS1 nije potvrđen)"
        );

        assert!(je_gs1_standard_za_prijem(
            BarcodeFormat::CODE_128,
            klasifikuj_barkod(BarcodeFormat::CODE_128, "]C10101234567890128")
        ));
        assert!(je_gs1_standard_za_prijem(
            BarcodeFormat::DATA_MATRIX,
            klasifikuj_barkod(BarcodeFormat::DATA_MATRIX, "]d20101234567890128")
        ));
        assert!(je_gs1_standard_za_prijem(
            BarcodeFormat::DATA_MATRIX,
            klasifikuj_barkod(
                BarcodeFormat::DATA_MATRIX,
                "https://id.gs1.org/01/01234567890128"
            )
        ));
        assert!(!je_gs1_standard_za_prijem(
            BarcodeFormat::EAN_13,
            klasifikuj_barkod(BarcodeFormat::EAN_13, "4006381333931")
        ));
        assert!(!je_gs1_standard_za_prijem(
            BarcodeFormat::CODE_128,
            klasifikuj_barkod(BarcodeFormat::CODE_128, "plain code 128")
        ));
    }

    #[test]
    fn rotates_luma_by_each_quadrant_and_ignores_row_padding() {
        let padded_frame = [1, 2, 99, 3, 4, 99, 5, 6, 99];

        let (rotated, width, height) = rotiraj_y_kadar(&padded_frame, 2, 3, 3, 0).unwrap();
        assert_eq!((width, height), (2, 3));
        assert_eq!(rotated, [1, 2, 3, 4, 5, 6]);

        let (rotated, width, height) = rotiraj_y_kadar(&padded_frame, 2, 3, 3, 90).unwrap();

        assert_eq!((width, height), (3, 2));
        assert_eq!(rotated, [5, 3, 1, 6, 4, 2]);

        let (rotated, width, height) = rotiraj_y_kadar(&padded_frame, 2, 3, 3, 180).unwrap();
        assert_eq!((width, height), (2, 3));
        assert_eq!(rotated, [6, 5, 4, 3, 2, 1]);

        let (rotated, width, height) = rotiraj_y_kadar(&padded_frame, 2, 3, 3, 270).unwrap();
        assert_eq!((width, height), (3, 2));
        assert_eq!(rotated, [2, 4, 6, 1, 3, 5]);
    }
}
