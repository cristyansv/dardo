//! Recordings as WAV files.

/// Append a file with one channel of 16-bit samples.
pub fn write(file: &mut Vec<u8>, samples: &[i16], rate: u32) {
    let bytes = 2 * samples.len() as u32;
    file.reserve(44 + 2 * samples.len());
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes()); // bytes that describe the format
    file.extend(1u16.to_le_bytes()); // plain numbers
    file.extend(1u16.to_le_bytes()); // one channel
    file.extend(rate.to_le_bytes());
    file.extend((2 * rate).to_le_bytes()); // bytes a second
    file.extend(2u16.to_le_bytes()); // bytes a sample
    file.extend(16u16.to_le_bytes()); // bits a sample
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    for sample in samples {
        file.extend(sample.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_the_one_python_writes() {
        // wave.open(..., "wb") with 1 channel, 2 bytes and 24000 Hz.
        let header = b"RIFF\x2a\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\xc0\x5d\0\0\x80\xbb\0\0\x02\0\x10\0data\x06\0\0\0";
        let mut file = b"before".to_vec();
        write(&mut file, &[1, -2, i16::MAX], 24_000);
        assert_eq!(file, [b"before", &header[..], b"\x01\0\xfe\xff\xff\x7f"].concat());
    }
}
