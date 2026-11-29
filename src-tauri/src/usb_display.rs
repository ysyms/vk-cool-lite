use rusb::{Context, DeviceHandle, Direction, Error as UsbError, TransferType, UsbContext};
use std::time::Duration;

pub const VK_VID: u16 = 0x374A;
pub const VK_PID: u16 = 0xA005;
pub const FRAME_WIDTH: u32 = 480;
pub const FRAME_HEIGHT: u32 = 480;
pub const FRAME_BYTES: usize = (FRAME_WIDTH * FRAME_HEIGHT * 2) as usize; // 460,800 bytes
const CHUNK_SIZE: usize = 0x20000; // 128 KB

#[derive(Debug, Clone, serde::Serialize)]
pub struct DeviceStatus {
    pub connected: bool,
    pub device_name: String,
    pub resolution: String,
    pub error: Option<String>,
}

pub struct UsbDisplay {
    handle: Option<DeviceHandle<Context>>,
    ep_out: u8,
    ep_in: u8,
    iface: u8,
    consecutive_errors: u32,
    last_error: Option<String>,
}

impl UsbDisplay {
    pub fn new() -> Self {
        Self {
            handle: None,
            ep_out: 0x01,
            ep_in: 0x81,
            iface: 0,
            consecutive_errors: 0,
            last_error: None,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.handle.is_some()
    }

    pub fn status(&self) -> DeviceStatus {
        DeviceStatus {
            connected: self.handle.is_some(),
            device_name: "Vk-Copl-08".to_string(),
            resolution: format!("{}x{}", FRAME_WIDTH, FRAME_HEIGHT),
            error: self.last_error.clone(),
        }
    }

    /// Open Vk-Copl-08 (VID 0x374A, PID 0xA005), claim Bulk interface, and send v2 init handshake (0x1003).
    pub fn connect(&mut self) -> Result<(), String> {
        self.disconnect();

        let ctx = Context::new().map_err(|e| format!("libusb 初始化失败: {e}"))?;
        let devices = ctx.devices().map_err(|e| format!("枚举 USB 设备失败: {e}"))?;

        for dev in devices.iter() {
            let Ok(desc) = dev.device_descriptor() else {
                continue;
            };
            if desc.vendor_id() != VK_VID || desc.product_id() != VK_PID {
                continue;
            }

            let config = dev
                .active_config_descriptor()
                .map_err(|e| format!("读取配置描述符失败: {e}"))?;

            let mut found_iface = None;
            let mut ep_out = 0u8;
            let mut ep_in = 0u8;

            for iface in config.interfaces() {
                for idesc in iface.descriptors() {
                    let mut out_addr = None;
                    let mut in_addr = None;
                    for ep in idesc.endpoint_descriptors() {
                        if ep.transfer_type() == TransferType::Bulk {
                            match ep.direction() {
                                Direction::Out => out_addr = Some(ep.address()),
                                Direction::In => in_addr = Some(ep.address()),
                            }
                        }
                    }
                    if let (Some(o), Some(i)) = (out_addr, in_addr) {
                        found_iface = Some(idesc.interface_number());
                        ep_out = o;
                        ep_in = i;
                        break;
                    }
                }
                if found_iface.is_some() {
                    break;
                }
            }

            let iface_num = found_iface.ok_or_else(|| "未找到 Bulk IN/OUT 端点".to_string())?;
            let handle = dev.open().map_err(|e| {
                format!("打开 USB 失败 ({e})，请先关闭 MythCool")
            })?;

            let _ = handle.set_auto_detach_kernel_driver(true);
            handle
                .claim_interface(iface_num)
                .map_err(|e| format!("占用接口 {iface_num} 失败: {e}"))?;

            let _ = handle.clear_halt(ep_out);
            let _ = handle.clear_halt(ep_in);

            self.handle = Some(handle);
            self.iface = iface_num;
            self.ep_out = ep_out;
            self.ep_in = ep_in;
            self.consecutive_errors = 0;
            self.last_error = None;

            // Exact MSDisplay v2 init handshake for PID 0xA005: cmd 0x1003, payload 0x00012345 (u32 LE)
            if let Err(e) = self.send_cmd_v2(0x1003, &0x00012345u32.to_le_bytes()) {
                // Retry once after draining stale IN buffer
                self.drain_in();
                if let Err(e2) = self.send_cmd_v2(0x1003, &0x00012345u32.to_le_bytes()) {
                    let msg = format!("设备握手失败: {e2} ({e})");
                    self.last_error = Some(msg.clone());
                    self.disconnect();
                    return Err(msg);
                }
            }
            return Ok(());
        }

        let err = "未检测到水冷设备 (374A:A005)".to_string();
        self.last_error = Some(err.clone());
        Err(err)
    }

    pub fn disconnect(&mut self) {
        if let Some(h) = self.handle.take() {
            // Optional graceful close command (0x0032, payload 0x04d2)
            let _ = h.release_interface(self.iface);
        }
    }

    fn drain_in(&self) {
        if let Some(ref handle) = self.handle {
            let mut junk = [0u8; 512];
            for _ in 0..4 {
                if handle.read_bulk(self.ep_in, &mut junk, Duration::from_millis(20)).is_err() {
                    break;
                }
            }
        }
    }

    fn write_bulk(&self, data: &[u8]) -> Result<(), UsbError> {
        let handle = self.handle.as_ref().ok_or(UsbError::NoDevice)?;
        let timeout = Duration::from_secs(2);
        let mut offset = 0;

        while offset < data.len() {
            let end = (offset + CHUNK_SIZE).min(data.len());
            let chunk = &data[offset..end];
            handle.write_bulk(self.ep_out, chunk, timeout)?;

            // MSDisplay protocol appends a zero-length packet when chunk size is a multiple of 4096
            if chunk.len() % 4096 == 0 {
                let _ = handle.write_bulk(self.ep_out, &[], timeout);
            }
            offset = end;
        }
        Ok(())
    }

    fn send_cmd_v2(&self, cmd: u16, payload: &[u8]) -> Result<Vec<u8>, String> {
        let handle = self.handle.as_ref().ok_or("设备未连接")?;
        let mut pkt = Vec::with_capacity(6 + payload.len());
        pkt.extend_from_slice(&cmd.to_le_bytes());
        pkt.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        pkt.extend_from_slice(payload);

        self.write_bulk(&pkt).map_err(|e| format!("命令写入失败: {e}"))?;

        // Use full 512-byte buffer to avoid LIBUSB_ERROR_OVERFLOW on WinUSB
        let mut resp = [0u8; 512];
        let n = handle
            .read_bulk(self.ep_in, &mut resp, Duration::from_secs(2))
            .map_err(|e| format!("命令响应失败: {e}"))?;

        if n < 2 {
            return Err("设备响应包过短".to_string());
        }
        let resp_cmd = u16::from_le_bytes([resp[0], resp[1]]);
        if resp_cmd != (cmd | 0x8000) {
            return Err(format!("响应指令不匹配: {resp_cmd:#06x}"));
        }
        Ok(resp[..n].to_vec())
    }

    /// Push a 480x480 16-bit frame (460,800 bytes) with transient retry so UI status never flickers.
    pub fn push_frame(&mut self, frame_rgb565: &[u8]) -> Result<(), String> {
        if frame_rgb565.len() != FRAME_BYTES {
            return Err(format!("帧长度异常: {}", frame_rgb565.len()));
        }
        if self.handle.is_none() {
            self.connect()?;
        }

        let len_bytes = (frame_rgb565.len() as u32).to_le_bytes();
        let attempt = |this: &UsbDisplay| -> Result<(), String> {
            this.send_cmd_v2(0x1001, &len_bytes)?;
            this.write_bulk(frame_rgb565)
                .map_err(|e| format!("像素传输失败: {e}"))
        };

        match attempt(self) {
            Ok(()) => {
                self.consecutive_errors = 0;
                self.last_error = None;
                Ok(())
            }
            Err(first_err) => {
                // Recover from transient stall or stale reply before declaring disconnected
                if let Some(ref h) = self.handle {
                    let _ = h.clear_halt(self.ep_out);
                    let _ = h.clear_halt(self.ep_in);
                }
                self.drain_in();

                if attempt(self).is_ok() {
                    self.consecutive_errors = 0;
                    self.last_error = None;
                    return Ok(());
                }

                self.consecutive_errors += 1;
                if self.consecutive_errors >= 3 || first_err.contains("NoDevice") {
                    self.last_error = Some(first_err.clone());
                    self.disconnect();
                }
                Err(first_err)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_diag() {
        let mut usb = UsbDisplay::new();
        println!("Connecting...");
        usb.connect().expect("connect failed");
        println!("Connected! Pushing 10 frames...");
        let frame = vec![0x1Fu8; FRAME_BYTES];
        for i in 0..10 {
            usb.push_frame(&frame).unwrap_or_else(|e| panic!("frame {i} failed: {e}"));
        }
        println!("All 10 frames pushed cleanly!");
        usb.disconnect();
    }
}
