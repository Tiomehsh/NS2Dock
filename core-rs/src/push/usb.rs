use super::mtp::Link;
use anyhow::{ensure, Context, Result};
use nusb::{
    descriptors::TransferType,
    transfer::{Buffer, Bulk, Direction, In, Out},
    DeviceInfo, Endpoint, MaybeFuture,
};
use std::{
    process::Command,
    time::{Duration, Instant},
};

const PUSH_PID: u16 = 0x201d;
const ALBUM_PID: u16 = 0x2061;

pub(crate) struct Device {
    input: Endpoint<Bulk, In>,
    output: Endpoint<Bulk, Out>,
    reuse: Option<Buffer>,
}

fn find_device(pid: u16, missing_msg: &str) -> Result<DeviceInfo> {
    nusb::list_devices()
        .wait()?
        .find(|d| d.vendor_id() == 0x057e && d.product_id() == pid)
        .context(missing_msg.to_string())
}

#[cfg(target_os = "macos")]
fn camera_only(tree: &str, registry: u64) -> bool {
    let mut nodes = tree
        .lines()
        .filter_map(|line| line.split_once("+-o ").map(|(_, name)| name));
    let Some(root) = nodes.next() else {
        return false;
    };
    if (!root.starts_with("Nintendo Switch 2@") && !root.starts_with("Nintendo Switch@"))
        || !root.contains(&format!("<class IOUSBHostDevice, id {registry:#x},"))
    {
        return false;
    }
    let mut interfaces = 0;
    let mut camera = false;
    for node in nodes {
        if node.contains("<class IOUSBHostDevice,") {
            return false;
        }
        if node.contains("<class IOUSBHostInterface,") {
            if !node.starts_with("MTP@") {
                return false;
            }
            interfaces += 1;
        }
        if node.contains("InterfaceUserClient,") {
            if !node.starts_with("ptpcamerad  <class AppleUSBHostInterfaceUserClient,") {
                return false;
            }
            camera = true;
        }
    }
    interfaces == 1 && camera
}

#[cfg(target_os = "macos")]
fn run_stdout(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8(out.stdout).ok())
        .flatten()
}

#[cfg(target_os = "macos")]
fn can_reclaim_from_camera(registry: u64) -> bool {
    let Some(apps) = run_stdout("/bin/ps", &["-axo", "comm="]) else {
        return false;
    };
    if apps
        .lines()
        .any(|p| p.ends_with("/Photos") || p.ends_with("/Image Capture"))
    {
        return false;
    }
    for name in ["Nintendo Switch 2", "Nintendo Switch"] {
        if let Some(tree) = run_stdout("/usr/sbin/ioreg", &["-r", "-n", name, "-w", "0"]) {
            if camera_only(&tree, registry) {
                return true;
            }
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn try_reclaim_camera(info: &DeviceInfo, pid: u16) -> Option<DeviceInfo> {
    let old_id = info.registry_entry_id();
    if !can_reclaim_from_camera(old_id) {
        return None;
    }
    let device = info.open().wait().ok()?;
    device.reset().wait().ok()?;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if let Ok(next) = find_device(pid, "") {
            if next.registry_entry_id() != old_id {
                return Some(next);
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

impl Device {
    pub(crate) fn open() -> Result<Self> {
        Self::open_pid(
            PUSH_PID,
            "未检测到 Switch 2 USB 设备 (057e:201d)，请先在 Switch 2 打开 SeedSwap USB 或 Sphaira MTP",
            "无法独占 USB 接口，请先关闭其他占用 USB 的软件或推出 Finder 挂载卷",
        )
    }

    pub(crate) fn open_album() -> Result<Self> {
        Self::open_pid(
            ALBUM_PID,
            "未检测到 Switch 2 相册连接，请用数据线插主机底部 USB-C 口，并在主机打开「设置 → 数据管理 → 管理画面照片和视频 → 以 USB 连接方式复制到电脑」",
            "无法访问 Switch 2 相册接口，请先关闭「照片」或「图像捕捉」后重试",
        )
    }

    fn open_pid(pid: u16, missing_msg: &str, busy_msg: &str) -> Result<Self> {
        let info = find_device(pid, missing_msg)?;
        let open_interface = |dev_info: &DeviceInfo| -> Result<nusb::Interface> {
            let device = dev_info.open().wait().context("无法打开 USB 设备")?;
            device
                .claim_interface(0)
                .wait()
                .context(busy_msg.to_string())
        };

        let interface = match open_interface(&info) {
            Ok(iface) => iface,
            Err(first_err) => {
                #[cfg(target_os = "macos")]
                {
                    if let Some(reconnected) = try_reclaim_camera(&info, pid) {
                        open_interface(&reconnected)?
                    } else {
                        return Err(first_err);
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    return Err(first_err);
                }
            }
        };

        let mut in_addr = 0x81u8;
        let mut out_addr = 0x01u8;
        if let Some(desc) = interface.descriptor() {
            for ep in desc.endpoints() {
                if ep.transfer_type() == TransferType::Bulk {
                    match ep.direction() {
                        Direction::In => in_addr = ep.address(),
                        Direction::Out => out_addr = ep.address(),
                    }
                }
            }
        }
        let input = interface.endpoint::<Bulk, In>(in_addr)?;
        let output = interface.endpoint::<Bulk, Out>(out_addr)?;
        ensure!(
            input.max_packet_size() > 0 && output.max_packet_size() > 0,
            "USB 批量端点无效"
        );
        Ok(Self {
            input,
            output,
            reuse: None,
        })
    }
}

impl Link for Device {
    fn packet_size(&self) -> usize {
        self.output.max_packet_size()
    }
    fn send(&mut self, data: &[u8], timeout: Duration) -> Result<()> {
        let mut buf = self
            .reuse
            .take()
            .filter(|b| b.capacity() >= data.len())
            .unwrap_or_else(|| self.output.allocate(data.len()));
        buf.clear();
        buf.extend_from_slice(data);
        let done = self.output.transfer_blocking(buf, timeout);
        done.status.context("USB 写入失败")?;
        ensure!(
            done.actual_len == data.len(),
            "USB 写入失败: sent={}/{}",
            done.actual_len,
            data.len()
        );
        self.reuse = Some(done.buffer);
        Ok(())
    }

    fn receive(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        let size = 65536usize.next_multiple_of(self.input.max_packet_size());
        let data = self
            .input
            .transfer_blocking(Buffer::new(size), timeout)
            .into_result()
            .context("USB 读取失败")?;
        Ok(data.to_vec())
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::camera_only;

    const TREE: &str = "+-o Nintendo Switch 2@00200000  <class IOUSBHostDevice, id 0x123, registered>\n  +-o MTP@0  <class IOUSBHostInterface, id 0x456, registered>\n  | +-o ptpcamerad  <class AppleUSBHostInterfaceUserClient, id 0xabc, active>";

    #[test]
    fn detects_ptpcamerad_claim_only() {
        assert!(camera_only(TREE, 0x123));
        assert!(camera_only(
            &TREE.replace("Nintendo Switch 2@", "Nintendo Switch@"),
            0x123
        ));
        assert!(!camera_only(TREE, 0x999));
        assert!(!camera_only(&TREE.replace("MTP@", "HID@"), 0x123));
        assert!(!camera_only(&TREE.replace("ptpcamerad", "NS2Dock"), 0x123));
        assert!(!camera_only("", 0x123));
    }
}
