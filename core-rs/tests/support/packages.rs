//! Build tiny synthetic packages from scratch. The only signing key is
//! ephemeral, and the expected exports are built independently of the CLI.
use super::Harness;
use aes::{
    cipher::{BlockEncrypt, KeyInit, KeyIvInit, StreamCipher},
    Aes128,
};
use rsa::{
    rand_core::{OsRng, RngCore},
    traits::PublicKeyParts,
    Pss, RsaPrivateKey,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use xts_mode::Xts128;

const BASE: u64 = 0x0100_0000_00AA_0000;
const PATCH: u64 = BASE + 0x800;
const DLC: u64 = BASE + 0x1001;
const HEADER: usize = 0xc00;
type Entry = (String, Vec<u8>);

fn archive(entries: &[Entry], hashed: bool) -> Vec<u8> {
    let mut names = Vec::new();
    let mut table = Vec::new();
    let mut payload = Vec::new();
    for (name, content) in entries {
        let n = if hashed { content.len().min(512) } else { 0 };
        table.extend((payload.len() as u64).to_le_bytes());
        table.extend((content.len() as u64).to_le_bytes());
        table.extend((names.len() as u32).to_le_bytes());
        table.extend((n as u32).to_le_bytes());
        if hashed {
            table.extend([0; 8]);
            table.extend(Sha256::digest(&content[..n]));
        }
        names.extend(name.as_bytes());
        names.push(0);
        payload.extend_from_slice(content);
    }
    let offset = 16 + table.len() + names.len();
    let padded = offset.next_multiple_of(if hashed { 512 } else { 16 });
    names.resize(names.len() + padded - offset, 0);
    let mut out = if hashed { b"HFS0" } else { b"PFS0" }.to_vec();
    out.extend((entries.len() as u32).to_le_bytes());
    out.extend((names.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(table);
    out.extend(names);
    out.extend(payload);
    out
}
fn nsp(entries: &[Entry]) -> Vec<u8> {
    archive(entries, false)
}
fn xci(entries: &[Entry]) -> Vec<u8> {
    let tree = archive(&[("secure".into(), archive(entries, true))], true);
    let mut data = vec![0; 512];
    data[0x100..0x104].copy_from_slice(b"HEAD");
    data[0x130..0x138].copy_from_slice(&512u64.to_le_bytes());
    data[0x138..0x140].copy_from_slice(&512u64.to_le_bytes());
    data[0x140..0x160].copy_from_slice(&Sha256::digest(&tree[..512]));
    data.extend(tree);
    data
}

fn metadata(id: u64, version: u32, kind: u8, members: &[Entry]) -> Vec<u8> {
    let mut data = vec![0; 0x28];
    data[..8].copy_from_slice(&id.to_le_bytes());
    data[8..12].copy_from_slice(&version.to_le_bytes());
    data[12] = kind;
    data[14] = 8;
    data[16..18].copy_from_slice(&(members.len() as u16).to_le_bytes());
    data[0x20..].copy_from_slice(&BASE.to_le_bytes());
    for (_, bytes) in members {
        let digest = Sha256::digest(bytes);
        data.extend(digest);
        data.extend(&digest[..16]);
        data.extend((bytes.len() as u64).to_le_bytes());
    }
    nsp(&[("mock.cnmt".into(), data)])
}

fn control() -> Vec<u8> {
    let mut data = vec![0; 0x3080];
    for (i, name) in [(0, "Sample Game"), (14, "样例游戏")] {
        let start = i * 0x300;
        data[start..start + name.len()].copy_from_slice(name.as_bytes());
    }
    data[0x3060..0x3065].copy_from_slice(b"1.0.0");
    let path = b"control.nacp";
    let mut table = vec![0; 32];
    table[16..24].copy_from_slice(&(data.len() as u64).to_le_bytes());
    table[28..32].copy_from_slice(&(path.len() as u32).to_le_bytes());
    table.extend(path);
    let mut root = vec![0; 0x50];
    root[0] = 0x50;
    root[0x38] = 0x50;
    root[0x40] = table.len() as u8;
    root[0x48] = (0x50 + table.len()) as u8;
    root.extend(table);
    root.extend(data);
    root
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

struct Samples {
    signer: RsaPrivateKey,
    xts: Xts128<Aes128>,
    area: Aes128,
    alternate_area: Aes128,
    ticket_key: Aes128,
    body: [u8; 16],
    rights: [u8; 16],
}
impl Samples {
    fn new(h: &Harness) -> Self {
        let header = random::<32>();
        let area = random::<16>();
        let alternate = random::<16>();
        let ticket = random::<16>();
        let mut keys = String::from("# generated\nignored = zz\n");
        for (name, bytes) in [
            ("header_key", &header[..]),
            ("key_area_key_application_00", &area),
            ("key_area_key_application_02", &alternate),
            ("titlekek_00", &ticket),
        ] {
            keys.push_str(&format!("{name} = {}\n", hex::encode(bytes)));
        }
        h.write(".switch/prod.keys", keys.as_bytes());
        h.cache(
            "versions",
            &json!({(format!("{BASE:016x}")):{"65536":"2026"}}),
        );
        let mut titles = json!({});
        for id in [BASE, PATCH, DLC] {
            titles[format!("{id:016X}")] = json!("Demo");
        }
        h.cache("titles_cache", &titles);
        Self {
            signer: RsaPrivateKey::new(&mut OsRng, 2048).unwrap(),
            xts: Xts128::new(
                Aes128::new_from_slice(&header[..16]).unwrap(),
                Aes128::new_from_slice(&header[16..]).unwrap(),
            ),
            area: Aes128::new(&area.into()),
            alternate_area: Aes128::new(&alternate.into()),
            ticket_key: Aes128::new(&ticket.into()),
            body: random(),
            rights: random(),
        }
    }
    fn program(&self) -> Vec<u8> {
        let mut data = vec![0; 0x284];
        data[..4].copy_from_slice(b"META");
        data[0x78..0x7c].copy_from_slice(&0x80u32.to_le_bytes());
        data[0x7c..0x80].copy_from_slice(&0x204u32.to_le_bytes());
        data[0x180..0x280].copy_from_slice(&self.signer.n().to_bytes_be());
        data[0x280..].copy_from_slice(b"ACID");
        nsp(&[("main.npdm".into(), data)])
    }
    fn ticket(&self, personal: bool) -> Entry {
        let mut data = vec![0; 0x2c0];
        data[..4].copy_from_slice(&0x010004u32.to_le_bytes());
        data[0x281] = u8::from(personal);
        data[0x2a0..0x2b0].copy_from_slice(&self.rights);
        let mut key = self.body.into();
        self.ticket_key.encrypt_block(&mut key);
        data[0x180..0x190].copy_from_slice(&key);
        (format!("{BASE:016x}.tik"), data)
    }
    fn area(&self, header: &mut [u8], cipher: &Aes128) {
        let bytes = &mut header[0x300..0x340];
        bytes.fill(0);
        bytes[32..48].copy_from_slice(&self.body);
        for block in bytes.chunks_exact_mut(16) {
            cipher.encrypt_block(aes::Block::from_mut_slice(block));
        }
    }
    fn entry(&self, kind: u8, id: u64, mut content: Vec<u8>, ticket: bool) -> Entry {
        let mut header = vec![0; HEADER];
        header[0x200..0x204].copy_from_slice(b"NCA3");
        header[0x204..0x207].copy_from_slice(&[1, kind, 1]);
        header[0x210..0x218].copy_from_slice(&id.to_le_bytes());
        header[0x240] = 6;
        let end = 6 + content.len().div_ceil(512) as u32;
        header[0x244..0x248].copy_from_slice(&end.to_le_bytes());
        let offset = if kind == 2 { 0x498 } else { 0x448 };
        header[offset..offset + 8].copy_from_slice(&(content.len() as u64).to_le_bytes());
        header[0x404] = 3;
        let mut iv = random::<16>();
        iv[8..].copy_from_slice(&((HEADER / 16) as u64).to_be_bytes());
        header[0x540..0x548].copy_from_slice(&iv[..8]);
        header[0x540..0x548].reverse();
        if ticket {
            header[0x230..0x240].copy_from_slice(&self.rights);
        } else {
            self.area(&mut header, &self.area);
        }
        if kind == 0 {
            let digest = Sha256::digest(&header[0x200..0x400]);
            let signature = self
                .signer
                .sign_with_rng(&mut OsRng, Pss::new_with_salt::<Sha256>(32), &digest)
                .unwrap();
            header[0x100..0x200].copy_from_slice(&signature);
        }
        content.resize(content.len().next_multiple_of(512), 0);
        ctr::Ctr64BE::<Aes128>::new(&self.body.into(), &iv.into()).apply_keystream(&mut content);
        self.xts
            .encrypt_area(&mut header, 512, 0, u128::to_be_bytes);
        header.extend(content);
        let id = hex::encode(&Sha256::digest(&header)[..16]);
        let suffix = if kind == 1 { ".cnmt.nca" } else { ".nca" };
        (format!("{id}{suffix}"), header)
    }
    // Simulate damage to our own sample after signing. Its original name,
    // content ID, and signature remain the reference for byte comparisons.
    fn damaged(&self, clean: &[Entry], revision: bool) -> Vec<Entry> {
        let mut copy = clean.to_vec();
        for (_, bytes) in &mut copy {
            let header = &mut bytes[..HEADER];
            self.xts.decrypt_area(header, 512, 0, u128::to_be_bytes);
            header[0x204] = 0;
            if revision {
                header[0x206] = 2;
                header[0x220] = 3;
                self.area(header, &self.alternate_area);
            }
            self.xts.encrypt_area(header, 512, 0, u128::to_be_bytes);
        }
        copy
    }
}

#[test]
fn signed_metadata_and_byte_exact_exports() {
    let h = Harness::new();
    let samples = Samples::new(&h);
    let members = [
        samples.entry(0, BASE, samples.program(), false),
        samples.entry(2, BASE, control(), false),
    ];
    let mut clean = vec![samples.entry(1, BASE, metadata(BASE, 0, 0x80, &members), false)];
    clean.extend(members);
    let mut bundle = clean.clone();
    for (tid, version, kind) in [(PATCH, 65536, 0x81), (DLC, 1, 0x82)] {
        bundle.push(samples.entry(1, tid, metadata(tid, version, kind, &[]), false));
    }
    let changed = samples.damaged(&clean, false);
    let revised = samples.damaged(&clean, true);
    let mut invalid = clean.clone();
    invalid[1].1[0x100] ^= 1;
    let mut damaged = changed.clone();
    *damaged.last_mut().unwrap().1.last_mut().unwrap() ^= 1;
    let signed = samples.entry(0, BASE, samples.program(), true);
    let inputs = [
        ("single.xci", xci(&clean)),
        ("all.xci", xci(&bundle)),
        ("all.nsp", nsp(&bundle)),
        ("fix.xci", xci(&changed)),
        ("fix.nsp", nsp(&changed)),
        ("revision.xci", xci(&revised)),
        ("invalid.nsp", nsp(&invalid)),
        ("ticket.nsp", nsp(&[signed.clone(), samples.ticket(false)])),
        ("personal.nsp", nsp(&[signed.clone(), samples.ticket(true)])),
        ("no-ticket.nsp", nsp(&[signed])),
        ("incomplete.nsp", nsp(&clean[..2])),
        (
            "unreadable.nsp",
            nsp(&[(clean[0].0.clone(), b"short".to_vec())]),
        ),
        ("damaged.xci", xci(&damaged)),
    ];
    let mut args = vec!["inspect"];
    for (name, data) in &inputs {
        h.write(name, data);
        args.push(name);
    }
    let response = h.ok(&args);
    let items = response["items"].as_array().unwrap();
    assert_eq!(items.len(), inputs.len());
    for (item, (name, _)) in items.iter().zip(&inputs) {
        assert_eq!(item["filename"], *name);
    }
    assert_eq!(items[0]["game_name"], "样例游戏");
    assert_eq!(items[0]["display_version"], "1.0.0");
    assert_eq!(items[0]["latest_official_ver"], 65536);
    assert_eq!(
        items[1]["recommended_name"],
        format!("SampleGame[{BASE:016X}][v65536].xci")
    );
    assert_eq!(items[1]["titles"].as_array().unwrap().len(), 3);
    assert_eq!(items[1]["has_bundled_dlc"], true);
    for (item, status) in items.iter().zip([
        "valid",
        "valid",
        "valid",
        "restorable",
        "restorable",
        "restorable",
        "invalid",
        "valid",
    ]) {
        assert_eq!(item["rsa_status"], status, "{}", item["filename"]);
    }
    assert_eq!(items[7]["ticket_count"], 1);
    for idx in [8, 9, 11] {
        assert_eq!(items[idx]["status"], "error");
        assert_eq!(items[idx]["can_normalize"], false);
    }
    let expected_titles = [nsp(&clean), nsp(&bundle[3..4]), nsp(&bundle[4..5])];
    let expected_xci = xci(&clean);
    for (i, (command, input)) in [
        ("split", "all.xci"),
        ("split", "fix.nsp"),
        ("normalize", "fix.xci"),
        ("normalize", "revision.xci"),
        ("normalize", "fix.nsp"),
        ("normalize", "all.nsp"),
    ]
    .into_iter()
    .enumerate()
    {
        let folder = format!("exports {i}");
        let destination = h.root.join(&folder);
        let mut args = vec![command, input, destination.to_str().unwrap()];
        if command == "split" && input == "fix.nsp" {
            args.push("--restore-cart-dist");
        }
        let events = h.events(&args, 0);
        let done = events.last().unwrap();
        assert_eq!(done["event"], "done");
        assert_eq!(done.get("ok").is_some(), command == "normalize");
        let outputs = done["outputs"].as_array().unwrap();
        let multi = input.starts_with("all");
        assert_eq!(outputs.len(), if multi { 3 } else { 1 });
        let restored_xci = !multi && input.ends_with(".xci");
        assert_eq!(
            events[0]["event"],
            if restored_xci { "start" } else { "split_start" }
        );
        assert!(events.iter().any(|item| item["event"] == "progress"));
        for (idx, output) in outputs.iter().enumerate() {
            let name = output["name"].as_str().unwrap();
            let path = format!("{folder}/{name}");
            assert!(name.is_ascii() && !name.contains('/'));
            assert_eq!(output["path"], json!(h.root.join(&path)));
            let expected = if restored_xci {
                assert_eq!(output["all_bit_exact"], true);
                &expected_xci
            } else {
                &expected_titles[idx]
            };
            assert_eq!(output["size"], expected.len());
            assert!(h.read(&path) == *expected, "byte mismatch: {path}");
            if !multi {
                assert_eq!(output["restored_sig_valid"], true);
                assert_eq!(output["inspect"]["rsa_status"], "valid");
            }
        }
        h.error(&args);
    }
    for path in [
        "invalid.nsp",
        "incomplete.nsp",
        "unreadable.nsp",
        "damaged.xci",
    ] {
        h.error(&["normalize", path, "rejected"]);
        let rejected = h.root.join("rejected");
        assert!(!rejected.exists() || fs::read_dir(rejected).unwrap().next().is_none());
    }
    for (name, bytes) in inputs {
        assert!(h.read(name) == bytes, "input changed: {name}");
    }
    h.decode(Some("--check-restorations"));
}

#[test]
fn nup_versions_invalid_headers_and_raw_parts() {
    let h = Harness::new();
    let name = "样例 [v65536].nup";
    h.write(
        name,
        format!("TOC\x01{BASE:016x}/{DLC:016X}/1.2.3").as_bytes(),
    );
    h.write("demo.nsz", b"test");
    h.write("invalid.nup", b"invalid");
    h.write("short.xci", b"HEAD");
    let response = h.ok(&["inspect", name, "demo.nsz", "invalid.nup", "short.xci"]);
    let items = &response["items"];
    assert_eq!(items[0]["display_version"], "1.2.3");
    assert_eq!(items[0]["primary_version"], 65536);
    assert_eq!(items[0]["primary_title_id"], format!("{BASE:016X}"));
    assert_eq!(items[0]["titles"][1]["type"], "AddOnContent");
    assert_eq!(items[0]["titles"][0]["ncas"], json!([]));
    assert_eq!(items[2]["status"], "error");
    assert_eq!(items[3]["status"], "error");
    h.write(
        ".switch/prod.keys",
        format!("header_key = {}\n", hex::encode(random::<32>())).as_bytes(),
    );
    assert_eq!(
        h.ok(&["inspect", "short.xci"])["items"][0]["format"],
        "unknown"
    );
    let args = ["split", "demo.nsz", "volumes", "--fat32"];
    let parts = h.ok(&args);
    let part = &parts["outputs"][0];
    assert_eq!(part["size"], 4);
    assert_eq!(part["type"], "Part");
    assert_eq!(part["name"], "Demo.nsz.00");
    h.error(&args);
    assert_eq!(h.read("volumes/Demo.nsz.00"), b"test");
    h.decode(None);
}
