use super::mtp::Link;
use anyhow::{ensure, Context, Result};
use nusb::{
    transfer::{Buffer, Bulk, In, Out},
    Endpoint, MaybeFuture,
};
use std::time::Duration;

pub(super) struct Device {
    input: Endpoint<Bulk, In>,
    output: Endpoint<Bulk, Out>,
    reuse: Option<Buffer>,
}

impl Device {
    pub fn open() -> Result<Self> {
        let info=nusb::list_devices().wait()?.find(|d|d.vendor_id()==0x057e&&d.product_id()==0x201d)
            .context("未检测到 Switch 2 MTP 设备 (057e:201d)，请先在 Switch 2 打开 SeedSwap USB 或 Sphaira MTP")?;
        let device = info.open().wait().context("无法打开 USB 设备")?;
        let interface = device
            .claim_interface(0)
            .wait()
            .context("无法独占 USB 接口，请先关闭其他占用 MTP 的软件或推出 Finder 挂载卷")?;
        let input = interface.endpoint::<Bulk, In>(0x81)?;
        let output = interface.endpoint::<Bulk, Out>(0x01)?;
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
