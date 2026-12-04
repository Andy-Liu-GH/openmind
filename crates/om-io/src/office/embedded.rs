//! 附件嵌入：把任意附件包装成 OLE `Package` 复合文档，供 Word/Excel 真正嵌进包里。
//!
//! OLE 包只需要两个流：`\u{1}Ole` 标记 20 字节，`\u{1}Ole10Native` 里放
//! 「flags + 标签 + 文件名 + 命令 + 原始字节」。结构按 MS-OLEDS 与 Apache POI
//! 的 Ole10Native 实现对齐；Word 的 `o:OLEObject ProgID="Package"` 双击即可
//! 还原原始文件。

use std::io::Write as _;

/// 把附件字节包成 OLE Package 复合文档。
pub(crate) fn ole_package(name: &str, data: &[u8]) -> Result<Vec<u8>, String> {
    let label = name.to_owned();
    let command = name.to_owned();
    let native = ole10_native(&label, name, &command, data);
    let path = std::env::temp_dir().join(format!(
        "om-ole-{}-{}.bin",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    let result = (|| {
        let mut compound = cfb::create(&path).map_err(|error| error.to_string())?;
        let mut marker = compound
            .create_stream("\u{1}Ole")
            .map_err(|error| error.to_string())?;
        // MS-OLEDS / POI：OLE 标记固定 20 字节
        marker
            .write_all(&[1, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
            .map_err(|error| error.to_string())?;
        drop(marker);
        let mut stream = compound
            .create_stream("\u{1}Ole10Native")
            .map_err(|error| error.to_string())?;
        stream
            .write_all(&native)
            .map_err(|error| error.to_string())?;
        drop(stream);
        drop(compound);
        std::fs::read(&path).map_err(|error| error.to_string())
    })();
    let _ = std::fs::remove_file(&path);
    result
}

fn ole10_native(label: &str, file_name: &str, command: &str, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(data.len() + 64);
    // flags1：Package 固定 2
    body.extend_from_slice(&2u16.to_le_bytes());
    body.extend_from_slice(label.as_bytes());
    body.push(0);
    body.extend_from_slice(file_name.as_bytes());
    body.push(0);
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&3u16.to_le_bytes());
    body.extend_from_slice(&((command.len() + 1) as u32).to_le_bytes());
    body.extend_from_slice(command.as_bytes());
    body.push(0);
    body.extend_from_slice(&(data.len() as u32).to_le_bytes());
    body.extend_from_slice(data);
    // 没有 UTF-16 扩展段时写一个 0 长度标记
    body.extend_from_slice(&0u16.to_le_bytes());
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;

    #[test]
    fn ole_package_round_trips_original_bytes() {
        let payload = b"OpenMind attachment payload".to_vec();
        let package = ole_package("示例.txt", &payload).expect("打包 OLE");
        let path = std::env::temp_dir().join(format!("om-ole-test-{}.bin", std::process::id()));
        std::fs::write(&path, &package).unwrap();
        let mut compound = cfb::open(&path).expect("复合文档可读");
        assert!(compound.is_stream("\u{1}Ole"));
        assert!(compound.is_stream("\u{1}Ole10Native"));
        let mut stream = compound.open_stream("\u{1}Ole10Native").unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        assert!(text.contains("OpenMind attachment payload"));
        drop(stream);
        drop(compound);
        let _ = std::fs::remove_file(&path);
    }
}
