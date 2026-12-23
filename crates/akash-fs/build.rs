//! Reads the bundled pictures while building, so that their size and colours always
//! come from the files themselves and cost nothing when AkashOS starts.

use std::{cmp::Reverse, env, error::Error, fmt::Write, fs, io::Cursor, path::Path, thread};

use image_webp::WebPDecoder;

/// Lightness, green to red, blue to yellow, in OKLab: distances match what an eye sees.
type Colour = [f32; 3];

const COLOURS: usize = 5;
const SAMPLES: usize = 20_000;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rerun-if-changed=seed/media");
    let folder = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("seed/media");
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "webp")
        {
            files.push(path);
        }
    }
    files.sort();

    let mut table = String::from("pub(crate) static PICTURES: &[Picture] = &[\n");
    let entries: Vec<_> = thread::scope(|scope| {
        let readers: Vec<_> = files
            .iter()
            .map(|path| scope.spawn(move || describe(path).map_err(|e| format!("{path:?}: {e}"))))
            .collect();
        readers.into_iter().map(|r| r.join().unwrap()).collect()
    });
    for entry in entries {
        table.push_str(&entry?);
    }
    table.push_str("];\n");
    fs::write(Path::new(&env::var("OUT_DIR")?).join("pictures.rs"), table)?;
    Ok(())
}

fn describe(path: &Path) -> Result<String, Box<dyn Error>> {
    let mut decoder = WebPDecoder::new(Cursor::new(fs::read(path)?))?;
    let (width, height) = decoder.dimensions();
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let mut pixels = vec![0; decoder.output_buffer_size().ok_or("too large")?];
    decoder.read_image(&mut pixels)?;

    let every = (pixels.len() / channels / SAMPLES).max(1);
    let samples = pixels
        .chunks_exact(channels)
        .step_by(every)
        .filter(|pixel| pixel.get(3).is_none_or(|alpha| *alpha > 127))
        .map(|pixel| to_oklab([pixel[0], pixel[1], pixel[2]]))
        .collect();

    let mut entry = String::new();
    writeln!(
        entry,
        "Picture {{ name: {:?}, width: {width}, height: {height}, palette: &{:?}, \
         bytes: include_bytes!({path:?}) }},",
        path.file_name().unwrap_or_default(),
        palette(samples),
    )?;
    Ok(entry)
}

/// The colours a picture is made of, the one covering most of it first.
fn palette(samples: Vec<Colour>) -> Vec<String> {
    let mut groups = vec![samples];
    while groups.len() < COLOURS {
        // Split the group that is least alike, where it differs most.
        let (spread, group, axis) = groups
            .iter()
            .enumerate()
            .flat_map(|(group, colours)| {
                (0..3).map(move |axis| (spread(colours, axis), group, axis))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        if spread < 0.01 {
            break;
        }
        let middle = mean(&groups[group])[axis];
        let (low, high) = groups
            .swap_remove(group)
            .into_iter()
            .partition(|colour| colour[axis] < middle);
        groups.extend([low, high]);
    }
    groups.sort_by_key(|colours| Reverse(colours.len()));
    let mut colours: Vec<_> = groups.iter().map(|group| to_hex(mean(group))).collect();
    colours.dedup();
    colours
}

fn mean(colours: &[Colour]) -> Colour {
    let count = colours.len().max(1) as f32;
    std::array::from_fn(|axis| colours.iter().map(|colour| colour[axis]).sum::<f32>() / count)
}

fn spread(colours: &[Colour], axis: usize) -> f32 {
    let middle = mean(colours)[axis];
    colours
        .iter()
        .map(|colour| (colour[axis] - middle).powi(2))
        .sum()
}

fn to_oklab(rgb: [u8; 3]) -> Colour {
    let [r, g, b] = rgb.map(|channel| {
        let channel = f32::from(channel) / 255.0;
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn to_hex([lightness, a, b]: Colour) -> String {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let [r, g, b] = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(|channel| {
        let channel = channel.clamp(0.0, 1.0);
        let channel = if channel <= 0.003_130_8 {
            channel * 12.92
        } else {
            1.055 * channel.powf(1.0 / 2.4) - 0.055
        };
        (channel * 255.0).round() as u8
    });
    format!("#{r:02x}{g:02x}{b:02x}")
}
