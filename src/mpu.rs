use core::task;
use cortex_m::peripheral::MPU;
use defmt::*;

// Enums for the MPU configuration
#[repr(u32)]
#[allow(non_camel_case_types)]
#[derive(Copy, Clone)]
enum MemoryAttributes {
    flash = 0x44,
    device = 0x04,
    sram = 0x40,
}

#[repr(u32)]
#[allow(non_camel_case_types)]
#[derive(Copy, Clone)]
enum MemoryType {
    flash = 0,
    sram = 1,
    device = 2,
}

#[allow(dead_code)]
#[derive(Copy, Clone)]
#[repr(u32)]
enum RegionNumber {
    Region0 = 0,
    Region1 = 1,
    Region2 = 2,
    Region3 = 3,
    Region4 = 4,
    Region5 = 5,
    Region6 = 6,
    Region7 = 7,
    Region8 = 8,
}

#[derive(Copy, Clone)]
#[repr(u32)]
enum XN {
    Executable = 0,
    NonExecutable = 1,
}

#[derive(Copy, Clone)]
#[repr(u32)]
enum XPN {
    ExecutionPermitted = 0b0,
    ExecutionForbidden = 0b1,
}

#[derive(Copy, Clone)]
#[allow(dead_code)]
#[repr(u32)]
enum AccessPermissions {
    RWPrivilegedOnly = 0b00,
    RWAny = 0b01,
    ROnlyPrivilegedOnly = 0b10,
    ROnlyAny = 0b11,
}
#[derive(Copy, Clone)]
#[allow(dead_code)]
#[repr(u32)]
enum Sharability {
    NonShareable = 0b00,
    Reserved = 0b01,
    OuterShareable = 0b10,
    InnerShareable = 0b11,
}

// Should be filled automatically using the svd or in a config file
#[derive(Copy, Clone)]
#[repr(u32)]
enum MemoryAddr {
    FlashBaseHandler = 0x08000000,
    FlashLimitHandler = 0x0803FFF0, // Limite ajustée à 256K
    FlashBaseShared = 0x08040000,
    FlashLimitShared = 0x0805FFF0, // Limite ajustée à 128K pour code partagé
    FlashBaseTask1 = 0x08060000,
    FlashLimitTask1 = 0x0807FFF0, // Limite ajustée à 128K
    FlashBaseTask2 = 0x08080000,
    FlashLimitTask2 = 0x0809FFF0, // Limite ajustée à 128K
    FlashBaseTask3 = 0x080A0000,
    FlashLimitTask3 = 0x080BFFF0, // Limite ajustée à 128K
    SharedBufferBase = 0x20000000,
    SharedBufferLimit = 0x200001F0, // Taille de 512 octets
    SRAMBase = 0x20000200,          // RAM après le buffer partagé
    SRAMLimit = 0x2003FFF0,         // 256K - 512 octets
    PeripheralsBase = 0x40000000,
    PeripheralsLimit = 0x4FFFFFF0,
}

#[derive(Copy, Clone)]
struct RegionConfig {
    number: RegionNumber,
    mtype: MemoryType,
    base: MemoryAddr,
    limit: MemoryAddr,
    xn: XN,
    xpn: XPN,
    ap: AccessPermissions,
    sharability: Sharability,
}

fn configure_region(config_region: RegionConfig) {
    unsafe {
        // Take a reference to the MPU
        let mpu = &*MPU::PTR;

        // Disable the MPU before configuration
        mpu.ctrl.write(0);

        // Data Synchronization Barrier
        // Force write of registers
        cortex_m::asm::dsb();

        // Instruction Synchronization Barrier
        // Flush the instruction pipeline and apply the new configuration
        cortex_m::asm::isb();

        // Configure MAIR (Memory Attribute Indirection Register)
        // Indice 0 → Normal Memory, Indice 1 → Device Memory, Indice 2 → SRAM
        // 0x44 = 0b01000100 : Flash Normal, Write-back
        // 0x04 = 0b00000100 : Device Memory
        // 0x40 = 0b01000000 : Normal, Write-back, non transient (SRAM)

        // Defining 3 memory attributes for 3 different regions
        // 4 attributes are possible (0-3) in MAIR0 register
        // 4 atrributes are possible (4-7) in MAIR1 register
        // 8 types of memory are possible (0-7) in the MPU_RLAR register
        // Each attribute is 8 bits long
        // We only use 3 attributes for this demo with MAIR0 register
        mpu.mair[0].write(
            ((MemoryAttributes::flash as u32) << 0)  // ATTRINDEX 0 → Flash (Normal, Write-back)
            | ((MemoryAttributes::sram as u32) << 8) // ATTRINDEX 1 → RAM (Write-back, cachable)
            | ((MemoryAttributes::device as u32) << 16), // ATTRINDEX 2 → Device Memory (SPI)
        );
        //debug!("MAIR: {:016b}", mpu.mair[0].read());
        // Select region number via MPU_RNR (Region NumbeR) for flash memory and remap zone
        //debug!("Region number: {:016b}", config_region.number.clone() as u32);
        mpu.rnr.write(config_region.number as u32);
        //debug!("RNR: {:016b}", mpu.rnr.read());
        // MPU_RBAR definition
        // MPU_RBAR is splitted into 4 parts:
        // |31 (BASE ADDR) 5|4 (SHARABILITY) 3|2 (ACCESS PERMISSION) 1|0 (XN)|
        // Base address for flash is remapped to 0x00000000 (see DDI0553B_y_armv8m_arm-1.pdf)
        // SHARABILITY:       0b00: Non-shareable
        //                    0b01: Reserved
        //                    0b10: Outer Shareable
        //                    0b11: Inner Shareable
        // ACCESS PERMISSION: 0b00: Read/write by privileged code only,
        //                    0b01: Read/write by any privilege level.
        //                    0b10: Read-only by privileged code only
        //                    0b11: Read-only by any privilege level
        // XN (Execute-Never):
        //                    0b0: Executable
        //                    0b1: Non-executable
        // In our case, Embassy needs the flash to be r/w & executable
        // to be able to run the priviledged code.
        //debug!("XN: {:032b}", config_region.xn as u32);
        //debug!("AP: {:032b}", config_region.ap as u32);
        //debug!("SHARABILITY: {:032b}", config_region.sharability as u32);
        //debug!("FLASH BASE: {:032b}", config_region.base as u32);
        mpu.rbar.write(
            ((config_region.base as u32) & 0xFFFFFFE0)
                | ((config_region.sharability as u32) << 3)
                | ((config_region.ap as u32) << 1)
                | ((config_region.xn as u32) << 0),
        );
        //debug!("RBAR: {:032b}", mpu.rbar.read());
        // MPU_RLAR definition
        // MPU_RLAR is splitted into 4 parts:
        // |31 (LIMIT ADDR) 5|4 PXN|3 (ATTR INDEX) 1|0 (EN)|
        // Limit address for flash is 0x1FFFFFF0 (must be aligned to 32 bytes)
        // PXN (Privileged eXecute Never):
        //                    0b0: Execution only permitted if read permitted
        //                    0b1: Execution from a privileged mode is not permitted
        // ATTR INDEX:        Select the index previously defined in MAIR
        // EN (Enable):       Enable the region:
        //                    0b0: Region is disabled
        //                    0b1: Region is enabled

        mpu.rlar.write(
            ((config_region.limit as u32 & 0xFFFFFFE0))
                //| ((config_region.xpn as u32) << 4) not armv81
                | ((config_region.mtype as u32) << 1)
                | 1,
        );
        // Data Synchronization Barrier
        // Force write of registers
        cortex_m::asm::dsb();

        // Instruction Synchronization Barrier
        // Flush the instruction pipeline and apply the new configuration
        cortex_m::asm::isb();

        debug!("Limit: {:032b}", config_region.limit as u32);
        error!("RLAR:  {:032b}", mpu.rlar.read());
        debug!("Mtype: {:032b}", config_region.mtype as u32);
    }
}

pub fn set_mpu() {
    // Limited & privileged flash region for the Embassy code
    let config_region = RegionConfig {
        number: RegionNumber::Region0,
        mtype: MemoryType::flash,
        base: MemoryAddr::FlashBaseHandler,
        limit: MemoryAddr::FlashLimitHandler,
        xn: XN::Executable,
        xpn: XPN::ExecutionPermitted,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable,
    };
    configure_region(config_region);
    info!("Privileged flash configured");

    // Limited & privileged flash region for the shared code
    let config_region = RegionConfig {
        number: RegionNumber::Region1,
        mtype: MemoryType::flash,
        base: MemoryAddr::FlashBaseShared,
        limit: MemoryAddr::FlashLimitShared,
        xn: XN::Executable,
        xpn: XPN::ExecutionPermitted,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable,
    };
    configure_region(config_region);
    info!("Shared flash configured");

    // Flash region for the first task
    let config_region = RegionConfig {
        number: RegionNumber::Region2,
        mtype: MemoryType::flash,
        base: MemoryAddr::FlashBaseTask1,
        limit: MemoryAddr::FlashLimitTask1,
        xn: XN::Executable,
        xpn: XPN::ExecutionPermitted,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable,
    };
    configure_region(config_region);
    info!("Flash task1 configured");

    // Flash region for the second task
    let config_region = RegionConfig {
        number: RegionNumber::Region3,
        mtype: MemoryType::flash,
        base: MemoryAddr::FlashBaseTask2,
        limit: MemoryAddr::FlashLimitTask2,
        xn: XN::Executable,
        xpn: XPN::ExecutionPermitted,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable,
    };
    configure_region(config_region);
    info!("Flash task2 configured");

    // Flash region for the second task
    let config_region = RegionConfig {
        number: RegionNumber::Region4,
        mtype: MemoryType::flash,
        base: MemoryAddr::FlashBaseTask3,
        limit: MemoryAddr::FlashLimitTask3,
        xn: XN::Executable,
        xpn: XPN::ExecutionPermitted,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable,
    };
    configure_region(config_region);
    info!("Flash task3 configured");

    // SRAM1 region for the Embassy stack
    let config_region = RegionConfig {
        number: RegionNumber::Region5,
        mtype: MemoryType::sram,
        base: MemoryAddr::SRAMBase,
        limit: MemoryAddr::SRAMLimit,
        xn: XN::NonExecutable,
        xpn: XPN::ExecutionForbidden,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable,
    };
    configure_region(config_region);
    info!("SRAM 1 configured");

    // Shared buffer region for unprivileged and privileged tasks
    // Can be shared with DMA, but not executable
    let config_region = RegionConfig {
        number: RegionNumber::Region6,
        mtype: MemoryType::sram,
        base: MemoryAddr::SharedBufferBase,
        limit: MemoryAddr::SharedBufferLimit,
        xn: XN::NonExecutable,
        xpn: XPN::ExecutionForbidden,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable,
    };
    configure_region(config_region);
    info!("SRAM for Shared Buffer configured");

    // Device memory region for peripherals
    let config_region = RegionConfig {
        number: RegionNumber::Region7,
        mtype: MemoryType::device,
        base: MemoryAddr::PeripheralsBase,
        limit: MemoryAddr::PeripheralsLimit,
        xn: XN::NonExecutable,
        xpn: XPN::ExecutionForbidden,
        ap: AccessPermissions::RWAny,
        sharability: Sharability::OuterShareable, // Ignored for device memory
    };
    configure_region(config_region);
    info!("Periph configured");

    // Enable the MPU
    unsafe {
        let mpu = &*MPU::PTR;
        info!("Reference to the MPU taken");
        mpu.ctrl.write(1);
        info!("MPU enabled");
        // Data Synchronization Barrier
        cortex_m::asm::dsb();
        // Instruction Synchronization Barrier
        cortex_m::asm::isb();
    }
    info!("MPU configured");
}

pub fn reconfigure_mpu_for_task(task_id: u32) {
    unsafe {
        // Take a reference to the MPU
        let mpu = &*MPU::PTR;

        // Disable the MPU before configuration
        mpu.ctrl.write(0);

        // Data Synchronization Barrier
        // Force write of registers
        cortex_m::asm::dsb();

        // Instruction Synchronization Barrier
        // Flush the instruction pipeline and apply the new configuration
        cortex_m::asm::isb();

        match task_id {
            2 => {
                // Task 2 is region 2 (blink is running), so we must disable region for 3 and 4
                mpu.rnr.write(2 as u32);
                mpu.rlar.write((0b0 as u32) << 1);
                mpu.rnr.write(3 as u32);
                mpu.rlar.write((0b0 as u32) << 0);
                mpu.rnr.write(4 as u32);
                mpu.rlar.write((0b0 as u32) << 0);
            }
            3 => {
                // Task 3 is region 3 (Button is running), so we must disable region for 2 and 4
                mpu.rnr.write(3 as u32);
                mpu.rlar.write((0b0 as u32) << 1);
                mpu.rnr.write(2 as u32);
                mpu.rlar.write((0b0 as u32) << 0);
                mpu.rnr.write(4 as u32);
                mpu.rlar.write((0b0 as u32) << 0);
            }
            4 => {
                // Task 4 is region 3 (Led is running), so we must disable region for 2 and 3
                mpu.rnr.write(4 as u32);
                mpu.rlar.write((0b0 as u32) << 1);
                mpu.rnr.write(2 as u32);
                mpu.rlar.write((0b0 as u32) << 0);
                mpu.rnr.write(3 as u32);
                mpu.rlar.write((0b0 as u32) << 0);
            }
            _ => {
                error!("Task ID not found");
            }
        }
        // Disable the MPU before configuration
        mpu.ctrl.write(1);

        // Data Synchronization Barrier
        // Force write of registers
        cortex_m::asm::dsb();

        // Instruction Synchronization Barrier
        // Flush the instruction pipeline and apply the new configuration
        cortex_m::asm::isb();
        info!("MPU reconfigured for task {}", task_id);
    }
}
