use super::*;
use std::{cell::RefCell, collections::VecDeque, fs, rc::Rc};

#[test]
fn fat32_queue_boundary_without_usb() -> Result<()> {
    use crate::cli::Cli;
    use clap::Parser;
    let dir = tempfile::tempdir()?;
    let keys = dir.path().join("empty.keys");
    fs::write(&keys, [])?;
    let mut cli = Cli::parse_from(["ns2dock-core", "usb-probe"]);
    cli.keys = Some(keys);
    let paths = [dir.path().join("empty.nsz"), dir.path().join("large.nsz")];
    fs::write(&paths[0], [])?;
    let file = fs::File::create(&paths[1])?;
    file.set_len((1 << 32) - 1)?;
    assert_eq!(
        Queue::prepare(&cli, "mtp_nsp", false, &paths)?.total,
        (1 << 32) - 1
    );
    file.set_len(1 << 32)?;
    let err = Queue::prepare(&cli, "mtp_nsp", false, &paths)
        .err()
        .context("4 GiB transfer should fail during queue preparation")?;
    assert!(err.to_string().contains("FAT32"));
    Ok(())
}

#[derive(Clone, Default)]
struct Mock {
    replies: VecDeque<Vec<u8>>,
    sends: Rc<RefCell<Vec<Vec<u8>>>>,
}
impl Link for Mock {
    fn packet_size(&self) -> usize {
        1024
    }
    fn send(&mut self, buf: &[u8], _: Duration) -> Result<()> {
        self.sends.borrow_mut().push(buf.to_vec());
        Ok(())
    }
    fn receive(&mut self, _: Duration) -> Result<Vec<u8>> {
        self.replies.pop_front().context("mock transfer timed out")
    }
}
impl Mock {
    fn ok(&mut self, tx: u32) {
        self.replies.push_back(packet(3, OK, tx, &[]));
    }
    fn data(&mut self, op: u16, tx: u32, data: &[u8]) {
        let mut frame = packet(2, op, tx, data);
        frame.extend(packet(3, OK, tx, &[]));
        // Header fragmentation and coalescing the next response are both legal.
        self.replies.push_back(frame[..5].to_vec());
        self.replies.push_back(frame[5..].to_vec());
    }
    fn storage(name: &str, id: u32, free: u64) -> Self {
        let mut link = Self::default();
        link.ok(0);
        link.data(STORAGE_IDS, 1, &words(&[1, id]));
        let mut desc = vec![0; 26];
        desc[14..22].copy_from_slice(&free.to_le_bytes());
        desc.extend(string(name).unwrap());
        link.data(STORAGE_INFO, 2, &desc);
        link
    }
}

fn sample(length: usize) -> Result<(tempfile::TempDir, Queue)> {
    let dir = tempfile::tempdir()?;
    let local = dir.path().join("demo");
    fs::write(&local, vec![42; length])?;
    Ok((
        dir,
        Queue {
            items: vec![Item {
                local,
                remote: "Demo.nsz".into(),
                size: length as u64,
            }],
            total: length as u64,
        },
    ))
}
#[test]
fn utf16_and_large_wire_length() -> Result<()> {
    let encoded = string("SD 📦")?;
    assert_eq!(encoded[0], 6);
    assert_eq!(read_string(&encoded, 0)?, "SD 📦");
    assert!(read_string(&encoded[..4], 0).is_err());
    assert!(string(&"s".repeat(255)).is_err());
    assert_eq!(u32_at(&header(2, SEND_OBJECT, 5, 1 << 32), 0)?, u32::MAX);
    assert!(array(&u32::MAX.to_le_bytes()).is_err());
    Ok(())
}
#[test]
fn internal_object_frames_and_zero_packet() -> Result<()> {
    let (_tmp, q) = sample(CHUNK + 1024 - 12)?;
    let mut link = Mock::storage("Add Home (Internal)", 0xffff_fffd, 1 << 34);
    for tx in 3..=5 {
        link.ok(tx);
    }
    let frames = Rc::clone(&link.sends);
    Session::open(link)?.send("nand", &q)?;
    let sent = frames.borrow();
    assert_eq!(sent.len(), 10);
    assert_eq!(sent[0], hex::decode("10000000010002100000000001000000")?);
    assert_eq!(sent[1], hex::decode("0c0000000100041001000000")?);
    assert_eq!(
        sent[3],
        hex::decode("200000000100089803000000fdffffffffffffff0030000000000000f4034000")?
    );
    assert_eq!(&sent[4][12..24], &hex::decode("010000000000000007dcffff")?);
    assert_eq!(read_string(&sent[4], 24)?, "Demo.nsz");
    assert_eq!(sent[5], hex::decode("0c00000001000d1004000000")?);
    assert_eq!(sent[6].len(), CHUNK);
    assert_eq!(&sent[6][..12], &hex::decode("0004400002000d1004000000")?);
    assert!(sent[6][12..].iter().all(|n| *n == 42));
    assert_eq!(sent[7], vec![42; 1024]);
    assert!(sent[8].is_empty());
    assert_eq!(sent[9], hex::decode("0c0000000100031005000000")?);
    Ok(())
}
#[test]
fn sd_folder_listing_and_creation() -> Result<()> {
    let (_tmp, q) = sample(41)?;
    let mut link = Mock::storage("SD Card", 7, 0);
    link.data(HANDLES, 3, &words(&[1, 21]));
    let mut obj = vec![0u8; 52];
    obj[4..6].copy_from_slice(&FOLDER.to_le_bytes());
    obj.extend(string("Switch")?);
    link.data(OBJECT_INFO, 4, &obj);
    for (t, p, n) in [(5, 21, 31), (7, 31, 41)] {
        link.data(HANDLES, t, &words(&[0]));
        link.replies
            .push_back(packet(3, OK, t + 1, &words(&[7, p, n])));
    }
    for tx in 9..=11 {
        link.ok(tx);
    }
    let frames = Rc::clone(&link.sends);
    Session::open(link)?.send("mtp_nsp", &q)?;
    let sent = frames.borrow();
    assert_eq!(&sent[3][12..], &words(&[7, 0, ROOT]));
    assert_eq!(&sent[6][12..], &words(&[7, 21]));
    assert_eq!(u32_at(&sent[7], 12 + 38)?, 21);
    assert_eq!(read_string(&sent[7], 12 + 52)?, "seedswap");
    assert_eq!(read_string(&sent[10], 12 + 52)?, "nsp");
    assert_eq!(&sent[11][12..], &words(&[7, 41, 0x3000, 0, 41]));
    Ok(())
}
#[test]
fn errors_and_cleanup() -> Result<()> {
    let (_tmp, q) = sample(64)?;
    for (desc, free, err) in [("SD", 256, "当前连接"), ("Add Home", 1, "目标空间不足")] {
        let mut link = Mock::storage(desc, 0xffff_fffe, free);
        link.ok(3);
        let frames = Rc::clone(&link.sends);
        assert!(Session::open(link)?
            .send("sd", &q)
            .unwrap_err()
            .to_string()
            .contains(err));
        assert_eq!(frames.borrow().len(), 4);
        assert_eq!(frames.borrow()[3], packet(1, CLOSE, 3, &[]));
    }
    let mut link = Mock::storage("Add Home (SD)", 0xffff_fffe, 128);
    link.ok(3);
    link.replies.push_back(packet(3, 0x2002, 4, &[]));
    link.ok(5);
    assert!(Session::open(link)?
        .send("sd", &q)
        .unwrap_err()
        .to_string()
        .contains("确认失败"));
    let mut link = Mock::default();
    link.ok(1);
    assert!(Session::open(link).is_err());
    let mut link = Mock::default();
    link.replies.push_back(vec![0; 12]);
    assert!(Session::open(link).is_err());
    assert!(Session::open(Mock::default()).is_err());
    Ok(())
}

#[test]
fn album_mtp_read_thumb_delete_and_resolve() -> Result<()> {
    let mut link = Mock::default();
    link.ok(0); // OpenSession

    // StorageInfo with read-only access_cap = 1
    link.data(STORAGE_IDS, 1, &words(&[1, 0x10001]));
    let mut sdesc = vec![0u8; 26];
    sdesc[4..6].copy_from_slice(&1u16.to_le_bytes());
    sdesc[14..22].copy_from_slice(&4096u64.to_le_bytes());
    sdesc.extend(string("Album")?);
    link.data(STORAGE_INFO, 2, &sdesc);

    // resolve_path("/Zelda/shot.jpg")
    link.data(HANDLES, 3, &words(&[1, 10]));
    let mut folder_obj = vec![0u8; 52];
    folder_obj[4..6].copy_from_slice(&FOLDER.to_le_bytes());
    folder_obj.extend(string("Zelda")?);
    link.data(OBJECT_INFO, 4, &folder_obj);

    link.data(HANDLES, 5, &words(&[1, 20]));
    let mut file_obj = vec![0u8; 52];
    file_obj[4..6].copy_from_slice(&0x3801u16.to_le_bytes());
    file_obj[8..12].copy_from_slice(&9u32.to_le_bytes());
    file_obj[14..18].copy_from_slice(&4u32.to_le_bytes());
    file_obj[26..30].copy_from_slice(&1920u32.to_le_bytes());
    file_obj[30..34].copy_from_slice(&1080u32.to_le_bytes());
    file_obj.extend(string("shot.jpg")?);
    file_obj.extend(string("20261220T143012")?);
    link.data(OBJECT_INFO, 6, &file_obj);

    // get_thumb(20)
    link.data(GET_THUMB, 7, b"JFIF");

    // get_object(20)
    link.data(GET_OBJECT, 8, b"123456789");

    // CloseSession
    link.ok(9);

    let mut session = Session::open(link)?;
    let storages = session.storages()?;
    assert_eq!(storages.len(), 1);
    assert!(!storages[0].deletable());

    let (handle, info) = session
        .resolve_path(0x10001, "/Zelda/shot.jpg")?
        .context("resolved object missing")?;
    assert_eq!(handle, 20);
    assert_eq!(info.size, 9);
    assert_eq!(info.width, 1920);
    assert_eq!(info.height, 1080);
    assert_eq!(info.thumb_size, 4);
    assert_eq!(info.capture_date, "20261220T143012");

    assert_eq!(session.get_thumb(20)?.as_deref(), Some(b"JFIF".as_slice()));

    let mut out = Vec::new();
    let mut last_done = 0;
    let n = session.get_object(20, 9, &mut out, |d| {
        last_done = d;
        Ok(())
    })?;
    assert_eq!(n, 9);
    assert_eq!(last_done, 9);
    assert_eq!(out, b"123456789");
    Ok(())
}
