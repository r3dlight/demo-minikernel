#![no_std]
#![no_main]

use core::arch::asm;
use core::str::from_utf8;
use cortex_m::interrupt;
//use cortex_m::peripheral::Peripherals;
//use cortex_m::peripheral::SCB;
use cortex_m::register::control;
use cortex_m::register::control::Npriv;
use defmt::*;
use embassy_executor::Spawner;
//use embassy_futures::join;
use core::sync::atomic::{AtomicU32, Ordering};
//use embassy_stm32::rcc::*;
use embassy_stm32::{
    exti::{AnyChannel, Channel, ExtiInput},
    gpio::{AnyPin, Level, Output, Pin, Pull, Speed},
    Config,
};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer, WithTimeout};
use {defmt_rtt as _, panic_probe as _};
mod mpu;
use mpu::{reconfigure_mpu_for_task, set_mpu};

use core::future::Future;
use core::pin::Pin as FPin;
use core::task::{Context, Poll};

// Wrapper to force the MPU to update when the Future is ready
struct MpuGuardedFuture<F: Future> {
    future: F,
    task_id: u32,
}

impl<F: Future> Future for MpuGuardedFuture<F> {
    type Output = F::Output;

    fn poll(mut self: FPin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let result = unsafe { self.as_mut().map_unchecked_mut(|s| &mut s.future) }.poll(cx);

        if result.is_ready() {
            request_mpu_update(self.task_id);
        }

        result
    }
}

// Helper function to create the wrapper
fn with_mpu<F: Future>(task_id: u32, future: F) -> MpuGuardedFuture<F> {
    request_mpu_update(task_id);
    MpuGuardedFuture { future, task_id }
}

static CURRENT_TASK_ID: AtomicU32 = AtomicU32::new(0);

#[link_section = ".vector_table"]
#[no_mangle]
pub static VECTOR_TABLE: [u32; 48] = [0; 48];

// User button status
#[derive(Copy, Clone)]
enum ButtonStatus {
    On,
    Off,
}

// Task IDs match regions numbers in the MPU
enum TaskId {
    Blink = 2,
    Button = 3,
    SharedBuffer = 4,
}

// Signal to communicate between tasks
static SIGNAL: Signal<CriticalSectionRawMutex, ButtonStatus> = Signal::new();
// Mutable shared buffer between privileged and unprivileged tasks
#[link_section = ".shared_buffer"]
static mut SHARED_BUFFER: [u8; 512] = [0; 512];

// Main privileged function
#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // Configure the MPU is blocking the execution
    // We want the MPU to be configured before anything else

    info!("Configuring the MPU...");
    set_mpu();
    info!("All configured");

    // Doing some RCC configuration
    let config = Config::default();
    /*{
        //config.rcc.hsi = Some(HSIPrescaler::DIV1);
        config.rcc.hsi = true;
        config.rcc.pll1 = Some(Pll {
            source: PllSource::HSI,
            prediv: PllPreDiv::DIV2,
            mul: PllMul::MUL10,
            divp: Some(PllDiv::DIV2),
            divq: Some(PllDiv::DIV8), // used by SPI1. 100Mhz.
            divr: None,
        });
        config.rcc.sys = Sysclk::PLL1_R; // 400 Mhz
        config.rcc.ahb_pre = AHBPrescaler::DIV2; // 200 Mhz
        config.rcc.apb1_pre = APBPrescaler::DIV2; // 100 Mhz
        config.rcc.apb2_pre = APBPrescaler::DIV2; // 100 Mhz
        config.rcc.apb3_pre = APBPrescaler::DIV2; // 100 Mhz
        //config.rcc.voltage_range = VoltageScale::RANGE1;
    }*/

    let p = embassy_stm32::init(config);

    info!("Press the USER button...");

    // Launch the GPIO tasks
    spawner.spawn(blink(p.PF4.degrade())).unwrap();
    spawner
        .spawn(button_pressed(p.PC13.degrade(), p.EXTI13.degrade()))
        .unwrap();

    unsafe {
        // Read the part of the buffer where the data has been written
        // The buffer is not written yet, so it should be empty
        let buffer_slice = &SHARED_BUFFER[..12]; // "Hello SPI !" is 12 bytes

        // Convert to UTF-8 str if valid
        if let Ok(text) = from_utf8(buffer_slice) {
            info!(
                "Content of the buffer from the privileged task (before): {}",
                text
            );
        } else {
            info!("Error: No valid UTF-8 found in the buffer !");
        }
    }
    // Launch the user task to write to the shared buffer
    spawner.spawn(user_task()).unwrap();
    // Wait a bit to for the buffer to be written by the user task
    Timer::after_millis(400).await;
    unsafe {
        // Read the part of the buffer where the data has been written
        let buffer_slice = &SHARED_BUFFER[..12]; // "Hello SPI !" is 12 bytes

        // Convert to UTF-8 str if valid
        if let Ok(text) = from_utf8(buffer_slice) {
            info!("Content of the buffer from the privileged task: {}", text);
        } else {
            info!("Error: No valid UTF-8 found in the buffer !");
        }
    }
}

// Blink the LED task
#[link_section = ".tache1_section"]
#[embassy_executor::task(pool_size = 1)]
async fn blink(led: AnyPin) {
    // Asking to update the MPU for the current task
    request_mpu_update(TaskId::Blink as u32);

    // As a user task can access peripherials, we can set the current task as unprivileged
    set_unpriviliged();

    let mut led = Output::new(led, Level::High, Speed::Low);
    let delay = Duration::from_millis(100 as u64);

    loop {
        if let Some(v) = with_mpu(TaskId::Blink as u32, SIGNAL.wait().with_timeout(delay))
            .await
            .ok()
        {
            info!("SIGNAL received !");
            match v {
                ButtonStatus::On => {
                    info!("High detected");
                    led.set_high();
                    with_mpu(TaskId::Blink as u32, Timer::after_millis(100)).await;
                }
                ButtonStatus::Off => {
                    info!("Low detected");
                    led.set_low();
                    with_mpu(TaskId::Blink as u32, Timer::after_millis(100)).await;
                }
            };
        }
    }
}

// Button pressed task
#[link_section = ".tache2_section"]
#[embassy_executor::task(pool_size = 2)]
async fn button_pressed(pc13: AnyPin, exti13: AnyChannel) {
    request_mpu_update(TaskId::Button as u32);

    // As a user task can access peripherials, we can also set the current task as unprivileged
    set_unpriviliged();

    let mut button = ExtiInput::new(pc13, exti13, Pull::Down);

    loop {
        //request_mpu_update(TaskId::Button as u32);
        with_mpu(TaskId::Button as u32, button.wait_for_rising_edge()).await;
        SIGNAL.signal(ButtonStatus::Off);

        with_mpu(TaskId::Button as u32, button.wait_for_falling_edge()).await;
        SIGNAL.signal(ButtonStatus::On);
    }
}

#[link_section = ".tache3_section"]
#[embassy_executor::task]
async fn user_task() {
    // Switch to task shared_buffer
    request_mpu_update(TaskId::SharedBuffer as u32);
    // Set the current task as unprivileged
    set_unpriviliged();
    unsafe {
        // Write some data to the shared buffer
        let data = b"Hello USER !";
        SHARED_BUFFER[..data.len()].copy_from_slice(data);
    }
    // Removing this info() to remove the need of the peripheral in the MPU
    // for the user tasks.
    info!("SHARED_BUFFER written from the user task ! ");
}

// Blocking & unsafe function, not a task
// Set the current task as unprivileged
// Must be shared between unprivileged tasks
#[link_section = ".shared_code"]
fn set_unpriviliged() {
    unsafe {
        // ARM: Check if the task is in Handler or Thread mode
        // via ipsr register
        let ipsr: u32;
        core::arch::asm!("mrs {}, ipsr", out(reg) ipsr);

        if ipsr == 0 {
            info!("Task is running in thread Mode");
        } else {
            info!("Task is running in handler Mode");
        }
        // Unsafe code to modify the CONTROL register
        // Read the current value of the CONTROL register
        let mut control_reg = control::read();
        // Set the nPRIV bit to unprivileged
        control_reg.set_npriv(Npriv::Unprivileged);
        // Write the new value
        control::write(control_reg);
        // Instruction & Data Synchronization Barrier
        cortex_m::asm::isb();
        cortex_m::asm::dsb();

        // Check if the task is unprivileged
        // Access to peripherls like usart should be forbidden
        // Remove any info() function to remove the need of the peripheral in the MPU
        if let Npriv::Unprivileged = control::read().npriv() {
            info!("User task is now unprivileged !");
        } else {
            info!("Error: User task is still privileged !");
            // Further actions required to handle the error
        }
        // Unsafe code to modify the CONTROL register
        // Try to set the task as privileged and see what happens
        let mut control_reg = control::read();
        // Set the nPRIV bit to unprivileged
        control_reg.set_npriv(Npriv::Unprivileged);
        // Write the new value
        control::write(control_reg);
        // Instruction & Data Synchronization Barrier
        cortex_m::asm::isb();
        cortex_m::asm::dsb();
        // Check if the task now privileged
        if let Npriv::Unprivileged = control::read().npriv() {
            info!("User task is still unprivileged !");
        } else {
            info!("Error: User task is now privileged !");
            // Further actions required to handle the error
        }
    }
}

#[link_section = ".shared_code"]
#[inline(never)]
fn request_mpu_update(task_id: u32) {
    unsafe {
        asm!(
            "svc #0",
            in("r1") task_id,  // Passer l'ID de la tâche au Kernel
            in("r0") 0,        // Passer le numéro de la SVC
            options(nostack)
        );
    }
}

#[cortex_m_rt::exception]
unsafe fn SVCall() {
    // Do not interrupt inside the SVCall handler
    let task_id: u32;
    let svc_number: u32;

    //  asm!(
    //     //"mov {0}, r0", // Lire l’ID de la tâche
    //     //out(reg) task_id
    //     "mov {0}, r0",         // Lire svc depuis R0
    //     "mov r0, r7",
    //     "mov {1}, r1",         // Lire task_id depuis R1
    //     out(reg) svc_number,
    //     out(reg) task_id,
    // );
    
    // r0 is out and marked as computed inside the asm! block
    // So the compiler won't use it to store any value
    unsafe {
        asm!(
            "mov r0, r0", // nop for asm! macro
            out("r0") svc_number,
            out("r1") task_id,
            options(nostack, nomem, preserves_flags),
        );

        info!("SVC_number: {}", svc_number);
        info!("Task ID: {}", task_id);
    
        interrupt::disable();
        
        //info!("SVC_number: {}", svc_number);
        // Store the task ID in a global variable with atomic access
        // and ordering SeqCst which is the strongest ordering
        //cortex_m::interrupt::free(|_| {
        CURRENT_TASK_ID.store(task_id, Ordering::SeqCst);
        //});
        //info!("Interrupt request to update MPU for task {}", task_id);
        reconfigure_mpu_for_task(task_id);
        interrupt::enable();
    }
}
