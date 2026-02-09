use esp_hal::delay::Delay;

pub struct RtosCtx<'a, UD> {
    pub now_ms: u64,
    pub tick_ms: u32,
    pub user: &'a mut UD,
}

pub trait Task<UD> {
    fn poll(&mut self, ctx: &mut RtosCtx<'_, UD>);
}

pub struct Scheduler {
    tick_ms: u32,
    now_ms: u64,
}

impl Scheduler {
    pub const fn new(tick_ms: u32) -> Self {
        Self { tick_ms, now_ms: 0 }
    }

    pub fn run<UD, const N: usize>(
        &mut self,
        delay: &mut Delay,
        user: &mut UD,
        tasks: &mut [&mut dyn Task<UD>; N],
    ) -> ! {
        let mut ctx = RtosCtx {
            now_ms: self.now_ms,
            tick_ms: self.tick_ms,
            user,
        };

        loop {
            delay.delay_millis(self.tick_ms);
            ctx.now_ms = ctx.now_ms.wrapping_add(self.tick_ms as u64);

            for task in tasks.iter_mut() {
                task.poll(&mut ctx);
            }
        }
    }
}