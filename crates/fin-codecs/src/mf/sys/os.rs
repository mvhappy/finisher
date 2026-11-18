//! The Windows edition, as far as codecs care (plan 6B-1 Task 8): an LTSC edition (Enterprise
//! LTSC and its N, evaluation and IoT forms) has no Microsoft Store, so may lack the Store codec
//! extensions (the report says "may lack" until an LTSC host verifies the list, Task 21).

use windows::Win32::System::SystemInformation::{
    GetProductInfo, OS_PRODUCT_TYPE, PRODUCT_ENTERPRISE_S, PRODUCT_ENTERPRISE_S_EVALUATION,
    PRODUCT_ENTERPRISE_S_N, PRODUCT_ENTERPRISE_S_N_EVALUATION,
};

/// `PRODUCT_IOTENTERPRISES` and `PRODUCT_IOTENTERPRISESK` (IoT Enterprise LTSC).
const IOT_LTSC: [u32; 2] = [0xBF, 0xCD];

/// Whether this is an LTSC edition.
pub(crate) fn ltsc() -> bool {
    let mut t = OS_PRODUCT_TYPE(0);
    // SAFETY: plain version numbers and a valid out-pointer; Windows 11 reports as 10.0.
    if !unsafe { GetProductInfo(10, 0, 0, 0, &mut t) }.as_bool() {
        return false;
    }
    [
        PRODUCT_ENTERPRISE_S,
        PRODUCT_ENTERPRISE_S_N,
        PRODUCT_ENTERPRISE_S_EVALUATION,
        PRODUCT_ENTERPRISE_S_N_EVALUATION,
    ]
    .contains(&t)
        || IOT_LTSC.contains(&t.0)
}
