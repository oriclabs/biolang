//! Figures as images in a terminal, by the three ways terminals take them:
//! the Kitty graphics protocol, iTerm2's inline images and Sixel, and
//! coloured half blocks for a terminal that has none of them.
//!
//! The encoders only make text. Whether a terminal can read it, and whether
//! standard output is one at all, is for the caller to settle.

use base64::{engine::general_purpose::STANDARD, Engine};
use std::fmt::Write;

/// How an image is written to a terminal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalImage {
    /// <https://sw.kovidgoyal.net/kitty/graphics-protocol/>
    Kitty,
    /// <https://iterm2.com/documentation-images.html>
    Iterm,
    /// DEC STD 070 and the VT330/VT340 programmer reference.
    Sixel,
    /// Two pixels to a cell, as a half block with its own colours.
    Blocks,
}

/// Pixels of opaque colour, row by row.
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[u8; 3]>,
}

/// The nominal cell, for the terminals that size an image in pixels.
const CELL: (usize, usize) = (10, 20);

/// Draw `svg` as an image at most `columns` wide and `rows` high.
pub fn render_svg_image(
    svg: &str,
    columns: usize,
    rows: usize,
    how: TerminalImage,
) -> Result<String, String> {
    let columns = columns.clamp(12, 400);
    let rows = rows.clamp(4, 200);
    let (width, height) = svg_size(svg)?;
    let (most_wide, most_high) = match how {
        TerminalImage::Blocks => (columns, rows * 2),
        _ => (columns * CELL.0, rows * CELL.1),
    };
    let fit = (most_wide as f32 / width).min(most_high as f32 / height);
    if how == TerminalImage::Blocks {
        return Ok(half_blocks(&rasterise(svg, fit)?));
    }
    if how == TerminalImage::Sixel {
        // Sixel has no scaling of its own.
        return Ok(sixel(&rasterise(svg, fit)?));
    }
    let cells = ((width * fit / CELL.0 as f32).round() as usize).max(1);
    // Twice the pixels, as most screens have them; the terminal scales it.
    let png = super::raster::png_bytes(svg, 2.0 * fit as f64).map_err(|e| e.to_string())?;
    Ok(match how {
        TerminalImage::Kitty => kitty(&png, cells),
        _ => iterm(&png, cells),
    })
}

fn parse(svg: &str) -> Result<resvg::usvg::Tree, String> {
    let options = resvg::usvg::Options {
        fontdb: super::svg_font_database(),
        ..Default::default()
    };
    resvg::usvg::Tree::from_str(svg, &options).map_err(|e| format!("could not parse SVG: {e}"))
}

fn svg_size(svg: &str) -> Result<(f32, f32), String> {
    let tree = parse(svg)?;
    if !tree.root().has_children() {
        return Err("the SVG draws nothing".to_string());
    }
    Ok((tree.size().width().max(1.0), tree.size().height().max(1.0)))
}

/// `svg` at `scale`, over white.
fn rasterise(svg: &str, scale: f32) -> Result<Pixels, String> {
    use resvg::tiny_skia;
    let tree = parse(svg)?;
    let side = |length: f32| (length * scale).round().max(1.0) as u32;
    let (width, height) = (side(tree.size().width()), side(tree.size().height()));
    let mut image = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| "could not allocate the image".to_string())?;
    image.fill(tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut image.as_mut(),
    );
    Ok(Pixels {
        width: width as usize,
        height: height as usize,
        rgb: image
            .pixels()
            .iter()
            .map(|pixel| [pixel.red(), pixel.green(), pixel.blue()])
            .collect(),
    })
}

/// A PNG by the Kitty graphics protocol, `columns` cells wide.
pub fn kitty(png: &[u8], columns: usize) -> String {
    let data = STANDARD.encode(png);
    // A chunk is at most 4096 bytes, and all but the last a multiple of 4.
    let chunks: Vec<&str> = data
        .as_bytes()
        .chunks(4096)
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or(""))
        .collect();
    let mut out = String::with_capacity(data.len() + chunks.len() * 16);
    for (index, chunk) in chunks.iter().enumerate() {
        let more = u8::from(index + 1 < chunks.len());
        if index == 0 {
            // a=T send and show, f=100 PNG, q=2 no reply, which would be
            // read as if it had been typed.
            let _ = write!(
                out,
                "\x1b_Ga=T,f=100,q=2,c={columns},m={more};{chunk}\x1b\\"
            );
        } else {
            let _ = write!(out, "\x1b_Gm={more};{chunk}\x1b\\");
        }
    }
    out
}

/// A PNG as an iTerm2 inline image, `columns` cells wide.
pub fn iterm(png: &[u8], columns: usize) -> String {
    format!(
        "\x1b]1337;File=size={};width={columns};preserveAspectRatio=1;inline=1:{}\x07",
        png.len(),
        STANDARD.encode(png)
    )
}

/// Half blocks in 24-bit colour: the upper pixel in the foreground, the lower
/// in the background.
pub fn half_blocks(image: &Pixels) -> String {
    let mut out = String::new();
    for row in (0..image.height).step_by(2) {
        if row > 0 {
            out.push('\n');
        }
        let mut last = None;
        for column in 0..image.width {
            let upper = image.rgb[row * image.width + column];
            let lower = image
                .rgb
                .get((row + 1) * image.width + column)
                .copied()
                .unwrap_or([255; 3]);
            if last != Some((upper, lower)) {
                let ([r, g, b], [r2, g2, b2]) = (upper, lower);
                let _ = write!(out, "\x1b[38;2;{r};{g};{b};48;2;{r2};{g2};{b2}m");
                last = Some((upper, lower));
            }
            out.push('\u{2580}');
        }
        out.push_str("\x1b[0m");
    }
    out
}

/// At most `most` colours that stand for those of the image, and which of
/// them each pixel takes, by median cut.
fn palette(image: &Pixels, most: usize) -> (Vec<[u8; 3]>, Vec<u8>) {
    use std::collections::HashMap;
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    for colour in &image.rgb {
        *counts.entry(*colour).or_default() += 1;
    }
    let mut colours: Vec<([u8; 3], usize)> = counts.into_iter().collect();
    colours.sort_unstable();
    let spread = |group: &[([u8; 3], usize)], channel: usize| {
        let values = group.iter().map(|(colour, _)| colour[channel]);
        values.clone().max().unwrap_or(0) - values.min().unwrap_or(0)
    };
    let mut groups = vec![colours];
    while groups.len() < most {
        // Split the group whose colours differ most, weighted by its pixels.
        let widest = |group: &Vec<([u8; 3], usize)>| {
            let channel = (0..3)
                .max_by_key(|&channel| spread(group, channel))
                .unwrap_or(0);
            let pixels: usize = group.iter().map(|(_, count)| count).sum();
            (
                f64::from(spread(group, channel)) * (pixels as f64).sqrt().sqrt(),
                channel,
            )
        };
        let Some((index, (score, channel))) = groups
            .iter()
            .map(widest)
            .enumerate()
            .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))
        else {
            break;
        };
        if score == 0.0 {
            break;
        }
        let mut group = groups.swap_remove(index);
        group.sort_unstable_by_key(|(colour, _)| (colour[channel], *colour));
        let total: usize = group.iter().map(|(_, count)| count).sum();
        let mut before = 0;
        let mut cut = 1;
        for (position, (_, count)) in group.iter().enumerate() {
            before += count;
            if before * 2 >= total {
                cut = (position + 1).clamp(1, group.len() - 1);
                break;
            }
        }
        let rest = group.split_off(cut);
        groups.push(group);
        groups.push(rest);
    }
    let mut chosen = Vec::with_capacity(groups.len());
    let mut index_of: HashMap<[u8; 3], u8> = HashMap::new();
    for (index, group) in groups.iter().enumerate() {
        let total: usize = group.iter().map(|(_, count)| count).sum();
        let mean = [0, 1, 2].map(|channel| {
            let sum: usize = group
                .iter()
                .map(|(colour, count)| colour[channel] as usize * count)
                .sum();
            ((sum + total / 2) / total.max(1)) as u8
        });
        chosen.push(mean);
        for (colour, _) in group {
            index_of.insert(*colour, index as u8);
        }
    }
    let pixels = image.rgb.iter().map(|colour| index_of[colour]).collect();
    (chosen, pixels)
}

/// The image as Sixel: bands of six rows, each drawn one colour at a time.
pub fn sixel(image: &Pixels) -> String {
    let (colours, pixels) = palette(image, 256);
    // Second parameter 1: a pixel that is not drawn keeps its background.
    // Raster attributes: square pixels, and the size.
    let mut out = format!("\x1bP0;1;0q\"1;1;{};{}", image.width, image.height);
    for (index, colour) in colours.iter().enumerate() {
        // Colours are in percent.
        let [r, g, b] = colour.map(|value| (u32::from(value) * 100 + 127) / 255);
        let _ = write!(out, "#{index};2;{r};{g};{b}");
    }
    for top in (0..image.height).step_by(6) {
        if top > 0 {
            out.push('-');
        }
        let bottom = (top + 6).min(image.height);
        let mut used: Vec<Option<Vec<u8>>> = vec![None; colours.len()];
        for row in top..bottom {
            for column in 0..image.width {
                let colour = pixels[row * image.width + column] as usize;
                used[colour].get_or_insert_with(|| vec![0; image.width])[column] |=
                    1 << (row - top);
            }
        }
        let mut first = true;
        for (index, bits) in used.iter().enumerate() {
            let Some(bits) = bits else { continue };
            if !first {
                out.push('$');
            }
            first = false;
            let _ = write!(out, "#{index}");
            let end = bits.iter().rposition(|bits| *bits != 0).unwrap_or(0) + 1;
            let mut column = 0;
            while column < end {
                let run = bits[column..end]
                    .iter()
                    .take_while(|bits_here| **bits_here == bits[column])
                    .count();
                let symbol = char::from(63 + bits[column]);
                if run > 3 {
                    let _ = write!(out, "!{run}{symbol}");
                } else {
                    (0..run).for_each(|_| out.push(symbol));
                }
                column += run;
            }
        }
    }
    out.push_str("\x1b\\");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><rect width="120" height="80" fill="#fff"/><rect x="20" y="10" width="50" height="40" fill="#e69f00"/><circle cx="90" cy="50" r="20" fill="#0072b2"/></svg>"##;

    fn pattern(width: usize, height: usize, colours: usize) -> Pixels {
        Pixels {
            width,
            height,
            rgb: (0..width * height)
                .map(|i| {
                    let c = (i * 7 + i / width * 3) % colours;
                    [
                        (c * 37 % 256) as u8,
                        (c * 91 % 256) as u8,
                        (c * 13 % 256) as u8,
                    ]
                })
                .collect(),
        }
    }

    /// Read Sixel as the VT340 manual describes it: `"` raster attributes, `#`
    /// colour, `!` repeat, `$` back to the left, `-` next band, and `?` to `~`
    /// six pixels with the least significant at the top.
    fn read_sixel(text: &str) -> Pixels {
        let body = text
            .strip_prefix("\x1bP")
            .and_then(|text| text.strip_suffix("\x1b\\"))
            .expect("a device control string");
        let (parameters, body) = body.split_once('q').expect("the sixel introducer");
        assert_eq!(parameters.split(';').count(), 3);
        let mut rest = body.chars().peekable();
        let mut numbers = |rest: &mut std::iter::Peekable<std::str::Chars>| {
            let mut found = vec![0usize];
            while let Some(c) = rest.peek().copied() {
                match c {
                    '0'..='9' => {
                        *found.last_mut().unwrap() =
                            found.last().unwrap() * 10 + c.to_digit(10).unwrap() as usize
                    }
                    ';' => found.push(0),
                    _ => break,
                }
                rest.next();
            }
            found
        };
        assert_eq!(rest.next(), Some('"'));
        let raster = numbers(&mut rest);
        assert_eq!(raster[..2], [1, 1]);
        let (width, height) = (raster[2], raster[3]);
        let mut image = vec![None; width * height];
        let mut registers = std::collections::HashMap::new();
        let (mut x, mut band, mut colour) = (0, 0, 0);
        while let Some(c) = rest.next() {
            let mut run = 1;
            let symbol = match c {
                '#' => {
                    let found = numbers(&mut rest);
                    colour = found[0];
                    assert!(colour < 256);
                    if found.len() == 5 {
                        assert_eq!(found[1], 2, "RGB");
                        assert!(found[2..].iter().all(|percent| *percent <= 100));
                        registers.insert(colour, [found[2], found[3], found[4]]);
                    }
                    continue;
                }
                '$' => {
                    x = 0;
                    continue;
                }
                '-' => {
                    x = 0;
                    band += 1;
                    continue;
                }
                '!' => {
                    run = numbers(&mut rest)[0];
                    rest.next().unwrap()
                }
                c => c,
            };
            assert!(('?'..='~').contains(&symbol), "{symbol:?}");
            let bits = symbol as u32 - 63;
            for _ in 0..run {
                for bit in 0..6 {
                    if bits >> bit & 1 == 1 {
                        let at = (band * 6 + bit) * width + x;
                        assert!(
                            image[at].replace(registers[&colour]).is_none(),
                            "drawn twice"
                        );
                    }
                }
                x += 1;
            }
        }
        Pixels {
            width,
            height,
            rgb: image
                .into_iter()
                .map(|pixel| {
                    pixel
                        .expect("every pixel is drawn")
                        .map(|percent| ((percent * 255 + 50) / 100) as u8)
                })
                .collect(),
        }
    }

    #[test]
    fn sixel_reads_back_as_the_image() {
        for (width, height, colours) in [(1, 1, 1), (7, 6, 3), (40, 13, 200), (33, 31, 256)] {
            let image = pattern(width, height, colours);
            let read = read_sixel(&sixel(&image));
            assert_eq!((read.width, read.height), (width, height));
            for (seen, drawn) in read.rgb.iter().zip(&image.rgb) {
                // Percent steps are 2.55 apart.
                assert!(
                    (0..3).all(|c| seen[c].abs_diff(drawn[c]) <= 2),
                    "{seen:?} {drawn:?}"
                );
            }
        }
    }

    #[test]
    fn more_colours_than_sixel_has_are_brought_together() {
        let image = Pixels {
            width: 64,
            height: 64,
            rgb: (0..4096)
                .map(|i| [(i % 64 * 4) as u8, (i / 64 * 4) as u8, 128])
                .collect(),
        };
        let read = read_sixel(&sixel(&image));
        let off: f64 = read
            .rgb
            .iter()
            .zip(&image.rgb)
            .map(|(a, b)| (0..3).map(|c| f64::from(a[c].abs_diff(b[c]))).sum::<f64>())
            .sum::<f64>()
            / 4096.0;
        assert!(off < 14.0, "mean difference {off}");
    }

    #[test]
    fn kitty_chunks_join_to_the_png() {
        let png: Vec<u8> = (0..10_000).map(|i| (i * i % 251) as u8).collect();
        let text = kitty(&png, 72);
        let mut data = String::new();
        let parts: Vec<&str> = text.split("\x1b\\").collect();
        assert_eq!(parts.last(), Some(&""));
        let parts = &parts[..parts.len() - 1];
        for (index, part) in parts.iter().enumerate() {
            let (keys, chunk) = part
                .strip_prefix("\x1b_G")
                .unwrap()
                .split_once(';')
                .unwrap();
            let last = index + 1 == parts.len();
            assert!(chunk.len() <= 4096);
            assert!(last || chunk.len() % 4 == 0);
            assert!(keys.ends_with(if last { "m=0" } else { "m=1" }), "{keys}");
            assert_eq!(
                index == 0,
                keys.starts_with("a=T,f=100,q=2,c=72,"),
                "{keys}"
            );
            data.push_str(chunk);
        }
        assert!(parts.len() > 1);
        assert_eq!(STANDARD.decode(data).unwrap(), png);
    }

    #[test]
    fn iterm_gives_the_size_and_the_png() {
        let text = iterm(&[1, 2, 3, 250], 60);
        let (head, data) = text
            .strip_prefix("\x1b]1337;File=")
            .and_then(|text| text.strip_suffix('\x07'))
            .and_then(|text| text.split_once(':'))
            .unwrap();
        assert_eq!(head, "size=4;width=60;preserveAspectRatio=1;inline=1");
        assert_eq!(STANDARD.decode(data).unwrap(), [1, 2, 3, 250]);
    }

    #[test]
    fn half_blocks_carry_two_rows_and_reset_each_line() {
        let image = Pixels {
            width: 2,
            height: 3,
            rgb: vec![
                [1, 2, 3],
                [1, 2, 3],
                [4, 5, 6],
                [4, 5, 6],
                [7, 8, 9],
                [0, 0, 0],
            ],
        };
        assert_eq!(
            half_blocks(&image),
            "\x1b[38;2;1;2;3;48;2;4;5;6m\u{2580}\u{2580}\x1b[0m\n\
             \x1b[38;2;7;8;9;48;2;255;255;255m\u{2580}\x1b[38;2;0;0;0;48;2;255;255;255m\u{2580}\x1b[0m"
        );
    }

    #[test]
    fn a_figure_keeps_its_shape_and_colours() {
        let text = render_svg_image(SVG, 60, 100, TerminalImage::Sixel).unwrap();
        let image = read_sixel(&text);
        assert_eq!((image.width, image.height), (600, 400));
        let at = |x: usize, y: usize| image.rgb[y * 600 + x];
        let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|c| a[c].abs_diff(b[c]) <= 4);
        assert!(near(at(5, 5), [255, 255, 255]));
        assert!(near(at(200, 100), [0xe6, 0x9f, 0]), "{:?}", at(200, 100));
        assert!(near(at(450, 250), [0, 0x72, 0xb2]), "{:?}", at(450, 250));
        let blocks = render_svg_image(SVG, 60, 10, TerminalImage::Blocks).unwrap();
        assert_eq!(blocks.lines().count(), 10);
        assert_eq!(
            blocks.lines().next().unwrap().matches('\u{2580}').count(),
            30
        );
        assert!(render_svg_image(SVG, 60, 20, TerminalImage::Kitty)
            .unwrap()
            .starts_with("\x1b_Ga=T,f=100,q=2,c=60,m="));
    }
}
