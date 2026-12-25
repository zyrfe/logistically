//! Writes a square picture as a PNG, without packing it.

pub fn write(path: &str, side: usize, pixels: &[[u8; 3]]) {
    let rows = pixels.chunks(side).flat_map(|row| std::iter::once(0).chain(row.iter().flatten().copied()));
    let raw: Vec<u8> = rows.collect();
    let blocks = raw.chunks(65_535);
    let last = blocks.len() - 1;
    let mut data = vec![0x78, 1];
    for (i, block) in blocks.enumerate() {
        let size = block.len() as u16;
        data.push((i == last) as u8);
        data.extend(size.to_le_bytes());
        data.extend((!size).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = raw.iter().fold((1, 0), |(a, b), &v| {
        let a = (a + v as u32) % 65_521;
        (a, (b + a) % 65_521)
    });
    data.extend((b << 16 | a).to_be_bytes());
    let side = (side as u32).to_be_bytes();
    let header = [&side[..], &side, &[8, 2, 0, 0, 0]].concat();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, body) in [(b"IHDR", header), (b"IDAT", data), (b"IEND", Vec::new())] {
        out.extend((body.len() as u32).to_be_bytes());
        let chunk = [&kind[..], &body].concat();
        out.extend(&chunk);
        out.extend(check(&chunk).to_be_bytes());
    }
    std::fs::write(path, out).expect("the picture is written");
    println!("{path}");
}

fn check(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |sum, &byte| {
        (0..8).fold(sum ^ byte as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 })
    })
}
