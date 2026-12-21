#![allow(unexpected_cfgs)]

use bt_hci::{cmd, param::ConnHandle};

cmd! {
    SetEventFilter(CONTROL_BASEBAND, 0x0005) {
        Params = u8;
        Return = ();
    }
}

cmd! {
    WriteLocalName(CONTROL_BASEBAND, 0x0013) {
        Params = [u8; 248];
        Return = ();
    }
}

cmd! {
    WritePageTimeout(CONTROL_BASEBAND, 0x0018) {
        Params = u16;
        Return = ();
    }
}

cmd! {
    WriteScanEnable(CONTROL_BASEBAND, 0x001a) {
        Params = u8;
        Return = ();
    }
}

cmd! {
    WritePageScanActivity(CONTROL_BASEBAND, 0x001c) {
        WritePageScanActivityParams {
            interval: u16,
            window: u16,
        }
        Return = ();
    }
}

cmd! {
    WriteAuthenticationEnable(CONTROL_BASEBAND, 0x0020) {
        Params = bool;
        Return = ();
    }
}

cmd! {
    WriteClassOfDevice(CONTROL_BASEBAND, 0x0024) {
        Params = [u8; 3];
        Return = ();
    }
}

cmd! {
    WriteAutomaticFlushTimeout(CONTROL_BASEBAND, 0x0028) {
        WriteAutomaticFlushTimeoutParams {
            handle: ConnHandle,
            timeout: u16,
        }
        Return = ();
    }
}

cmd! {
    WriteInquiryMode(CONTROL_BASEBAND, 0x0045) {
        Params = u8;
        Return = ();
    }
}

cmd! {
    WritePageScanType(CONTROL_BASEBAND, 0x0047) {
        Params = u8;
        Return = ();
    }
}

cmd! {
    WriteSimplePairingMode(CONTROL_BASEBAND, 0x0056) {
        Params = bool;
        Return = ();
    }
}

cmd! {
    WriteDefaultLinkPolicySettings(LINK_POLICY, 0x000f) {
        Params = u16;
        Return = ();
    }
}

cmd! {
    PinCodeRequestNegativeReply(LINK_CONTROL, 0x000e) {
        Params = bt_hci::param::BdAddr;
        Return = bt_hci::param::BdAddr;
    }
}

cmd! {
    ReadBufferSize(INFO_PARAMS, 0x0005) {
        Params = ();
        Return = ();
    }
}

cmd! {
    ReadRomVersion(VENDOR_SPECIFIC, 0x006d) {
        Params = ();
        Return = ();
    }
}

cmd! {
    ReadReg16(VENDOR_SPECIFIC, 0x0061) {
        Params = [u8; 5];
        Return = ();
    }
}

cmd! {
    DownloadFirmware(VENDOR_SPECIFIC, 0x0020) {
        DownloadFirmwareParams<'a> {
            index: u8,
            data: &'a [u8],
        }
        Return = ();
    }
}
