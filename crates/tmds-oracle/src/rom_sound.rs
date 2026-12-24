//! The game's sound driver as it is on the cartridge: the ROM's ARM7 program under Unicorn (cargo feature `unicorn`, see [`crate::rom_arm`]).
//!
//! The decompilation has the driver's sequencer and its channels as headers only (`SND_SeqMain`, `SND_ExChannelMain`), so the machine code
//! itself is the reference. Its functions are called in the order of the sound thread's loop (`SndThread`, `snd_main.c`), one round for each period.
//! Addresses are pinned to the supported ROM; they were found by the driver's tables and the thread's calls.
//!
//! What is not the ROM's here:
//! - The sound registers are plain memory. That a recording has ended, which the hardware tells by a bit, the caller has to say ([`RomSound::end`]).
//! - The two tables of the console's BIOS, which is not on the cartridge. `SND_CalcTimer` and `SND_CalcChannelVolume` have the same tables in
//!   the SDK's source, for programs without that BIOS; the caller hands them over.

use unicorn_engine::{Arch, ArmCpuModel, HookType, Mode, Prot, RegisterARM, Unicorn};

use crate::rom_arm::{RETURN_ADDR, RomArmError, call, emu_err};

const EX_CHANNEL_INIT: u32 = 0x037f_f130;
const SEQ_INIT: u32 = 0x037f_febc;
const UPDATE_EX_CHANNEL: u32 = 0x037f_f18c;
const SEQ_MAIN: u32 = 0x037f_ff20;
const EX_CHANNEL_MAIN: u32 = 0x037f_f378;
const PREPARE_SEQ: u32 = 0x0380_0080;
const START_PREPARED_SEQ: u32 = 0x0380_02bc;
const SET_TRACK_ALLOCATABLE_CHANNEL: u32 = 0x0380_0518;
const LOCK_CHANNEL: u32 = 0x037f_fbac;
const SET_PLAYER_PARAM: u32 = 0x0380_0670;
const SET_TRACK_PARAM: u32 = 0x0380_06b4;
const CALC_TIMER: u32 = 0x037f_ec78;
const CALC_CHANNEL_VOLUME: u32 = 0x037f_eda4;
/// `SNDi_DecibelSquareTable`.
const DECIBEL_SQUARE: u64 = 0x0380_6d58;

/// The driver's `svc` numbers.
const GET_PITCH_TABLE: u16 = 0xdf1b;
const GET_VOLUME_TABLE: u16 = 0xdf1c;

/// Main memory, as often as the ARM7 sees it.
const MAIN_RAM: u64 = 0x0200_0000;
const MAIN_RAM_SIZE: u64 = 0x0100_0000;
/// The ARM7's own memory and its mirror.
const WORK_RAM: u64 = 0x037f_0000;
const WORK_RAM_SIZE: u64 = 0x2_0000;
const STACK_TOP: u64 = 0x0380_ff00;
const IO: u64 = 0x0400_0000;
const SOUND_REGISTERS: u64 = 0x0400_0400;
/// Where the archive lies: free in this set-up.
pub const ARCHIVE: u32 = 0x0210_0000;
const ARCHIVE_END: u64 = 0x0238_0000;

/// The tables of the BIOS, of 768 and 724 entries.
#[derive(Debug, Clone)]
pub struct BiosTables {
    pub pitch: Vec<u16>,
    pub volume: Vec<u8>,
}

#[derive(Debug, Default)]
struct Seen {
    /// How often each channel has been started.
    starts: [u32; 16],
    fault: Option<String>,
}

/// One sound channel's registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundChannel {
    pub control: u32,
    /// Where its data is. The register can only be written on the DS.
    pub source: u32,
    pub timer: u16,
    pub loop_start: u16,
    pub length: u32,
    /// How often its start bit has been written.
    pub starts: u32,
}

/// The driver, with nothing to play yet.
pub struct RomSound {
    emu: Unicorn<'static, Seen>,
}

impl RomSound {
    /// Loads the ARM7 program and moves its parts to where its own start code puts them.
    pub fn from_rom(rom: &[u8], tables: BiosTables) -> Result<Self, RomArmError> {
        let bad = |why: &str| RomArmError::BadHeader(why.to_owned());
        let word = |from: &[u8], at: usize| {
            let b = from.get(at..at + 4).and_then(|b| b.try_into().ok());
            b.map(u32::from_le_bytes).ok_or_else(|| bad("cut off"))
        };
        let (offset, ram, size) = (
            word(rom, 0x30)? as usize,
            word(rom, 0x38)?,
            word(rom, 0x3c)? as usize,
        );
        let program = rom.get(offset..offset + size);
        let program = program.ok_or_else(|| bad("the ARM7 program is past the ROM"))?;

        let mut emu = Unicorn::new_with_data(Arch::ARM, Mode::ARM, Seen::default());
        let emu_ref = emu.as_mut().map_err(|e| emu_err(*e))?;
        // Its code is ARMv4T, of which this one's is an extension.
        emu_ref
            .ctl_set_cpu_model(ArmCpuModel::Model_946 as i32)
            .map_err(emu_err)?;
        for (at, size) in [
            (MAIN_RAM, MAIN_RAM_SIZE),
            (WORK_RAM, WORK_RAM_SIZE),
            (IO, 0x1000),
            (RETURN_ADDR, 0x1000),
        ] {
            emu_ref.mem_map(at, size, Prot::ALL).map_err(emu_err)?;
        }
        // The start code's list: address, size and size of the zeros of each part, whose bytes follow each other.
        let inside = |address: u32| address.wrapping_sub(ram) as usize;
        let list = inside(word(program, 0x104)?);
        let (mut at, end) = (word(program, list)?, word(program, list + 4)?);
        let mut from = inside(word(program, list + 8)?);
        while at < end {
            let part = inside(at);
            let (to, size) = (word(program, part)?, word(program, part + 4)? as usize);
            let bytes = program.get(from..from + size);
            let bytes = bytes.ok_or_else(|| bad("a part of the ARM7 program is cut off"))?;
            emu_ref.mem_write(to.into(), bytes).map_err(emu_err)?;
            from += size;
            at += 12;
        }
        emu_ref
            .add_intr_hook(move |uc, _| {
                let pc = uc.reg_read(RegisterARM::PC).unwrap_or(0);
                let index = uc.reg_read(RegisterARM::R0).unwrap_or(0) as usize;
                let mut svc = [0; 2];
                let _ = uc.mem_read(pc.wrapping_sub(2), &mut svc);
                let value = match u16::from_le_bytes(svc) {
                    GET_PITCH_TABLE => tables.pitch.get(index).map(|v| u64::from(*v)),
                    GET_VOLUME_TABLE => tables.volume.get(index).map(|v| u64::from(*v)),
                    _ => None,
                };
                match value {
                    Some(v) => {
                        let _ = uc.reg_write(RegisterARM::R0, v);
                    }
                    None => {
                        let what = format!("a call of the BIOS before {pc:#x} with {index:#x}");
                        uc.get_data_mut().fault.get_or_insert(what);
                        let _ = uc.emu_stop();
                    }
                }
            })
            .map_err(emu_err)?;
        emu_ref
            .add_mem_hook(
                HookType::MEM_WRITE,
                SOUND_REGISTERS,
                SOUND_REGISTERS + 0xff,
                |uc, _, address, size, value| {
                    if address & 0xf == 3 && size == 1 && value & 0x80 != 0 {
                        let channel = (address >> 4 & 0xf) as usize;
                        uc.get_data_mut().starts[channel] += 1;
                    }
                    true
                },
            )
            .map_err(emu_err)?;
        let mut sound = Self {
            emu: emu.map_err(emu_err)?,
        };
        sound.call(EX_CHANNEL_INIT, &[])?;
        sound.call(SEQ_INIT, &[])?;
        Ok(sound)
    }

    fn call(&mut self, addr: u32, args: &[u32]) -> Result<u32, RomArmError> {
        let (args, more) = args.split_at(args.len().min(4));
        let more: Vec<u8> = more.iter().flat_map(|a| a.to_le_bytes()).collect();
        self.emu.mem_write(STACK_TOP, &more).map_err(emu_err)?;
        let r0 = call(&mut self.emu, STACK_TOP, addr, args);
        match self.emu.get_data_mut().fault.take() {
            Some(why) => Err(RomArmError::Emulator(why)),
            None => r0,
        }
    }

    /// Puts the archive into memory and starts a piece, as the game's calls do that reach the driver: `notes`, `bank` and `waves` are offsets of the
    /// notes, of the bank's file and of its wave archive's file; `locked` the channels that somebody else has taken; `volume` what the game's volume
    /// makes of it, in tenths of a decibel.
    pub fn play(
        &mut self,
        archive: &[u8],
        [notes, bank, waves]: [u32; 3],
        [channels, locked]: [u16; 2],
        priority: u8,
        volume: i16,
    ) -> Result<(), RomArmError> {
        if u64::from(ARCHIVE) + archive.len() as u64 > ARCHIVE_END {
            return Err(RomArmError::BadHeader("the archive is too large".into()));
        }
        self.emu
            .mem_write(ARCHIVE.into(), archive)
            .map_err(emu_err)?;
        // `SND_AssignWaveArc`: the bank's first link.
        let link = (ARCHIVE + waves).to_le_bytes();
        self.emu
            .mem_write(u64::from(ARCHIVE + bank) + 0x18, &link)
            .map_err(emu_err)?;
        const ALL: u32 = 0xffff;
        // `SNDPlayer::prio` and `SNDTrack::extFader`.
        let (player_priority, track_fader) = (4, 0xa);
        self.call(LOCK_CHANNEL, &[locked.into(), 0])?;
        self.call(PREPARE_SEQ, &[0, ARCHIVE + notes, 0, ARCHIVE + bank])?;
        self.call(SET_TRACK_ALLOCATABLE_CHANNEL, &[0, ALL, channels.into()])?;
        self.call(SET_PLAYER_PARAM, &[0, player_priority, priority.into(), 1])?;
        self.call(
            SET_TRACK_PARAM,
            &[0, ALL, track_fader, i32::from(volume) as u32, 2],
        )?;
        self.call(START_PREPARED_SEQ, &[0])?;
        Ok(())
    }

    /// The first part of a round of the sound thread. The registers then hold what the round before has decided.
    pub fn write(&mut self) -> Result<(), RomArmError> {
        self.call(UPDATE_EX_CHANNEL, &[])?;
        Ok(())
    }

    /// The rest of the round: the notes, and what becomes of them. Here it looks at the busy bits.
    pub fn decide(&mut self) -> Result<(), RomArmError> {
        self.call(SEQ_MAIN, &[1])?;
        self.call(EX_CHANNEL_MAIN, &[1])?;
        Ok(())
    }

    pub fn channels(&self) -> Result<[SoundChannel; 16], RomArmError> {
        let mut all = [0; 0x100];
        self.emu
            .mem_read(SOUND_REGISTERS, &mut all)
            .map_err(emu_err)?;
        let starts = self.emu.get_data().starts;
        let word = |at: usize| u32::from_le_bytes([all[at], all[at + 1], all[at + 2], all[at + 3]]);
        Ok(std::array::from_fn(|c| {
            let at = 16 * c;
            SoundChannel {
                control: word(at),
                source: word(at + 4),
                timer: word(at + 8) as u16,
                loop_start: (word(at + 8) >> 16) as u16,
                length: word(at + 12),
                starts: starts[c],
            }
        }))
    }

    /// A channel's recording has come to its end: the hardware clears its busy bit.
    pub fn end(&mut self, channel: usize) -> Result<(), RomArmError> {
        let at = SOUND_REGISTERS + 16 * channel as u64 + 3;
        let mut high = [0];
        self.emu.mem_read(at, &mut high).map_err(emu_err)?;
        self.emu.mem_write(at, &[high[0] & 0x7f]).map_err(emu_err)
    }

    /// `SND_CalcTimer`.
    pub fn timer(&mut self, recorded: u16, pitch: i32) -> Result<u16, RomArmError> {
        Ok(self.call(CALC_TIMER, &[recorded.into(), pitch as u32])? as u16)
    }

    /// `SND_CalcChannelVolume`: the divider in the high byte, the factor in the low one.
    pub fn volume(&mut self, tenths: i32) -> Result<u16, RomArmError> {
        Ok(self.call(CALC_CHANNEL_VOLUME, &[tenths as u32])? as u16)
    }

    /// `SND_CalcDecibelSquare`'s table.
    pub fn decibel_square(&self) -> Result<[i16; 128], RomArmError> {
        let mut all = [0; 256];
        self.emu
            .mem_read(DECIBEL_SQUARE, &mut all)
            .map_err(emu_err)?;
        Ok(std::array::from_fn(|i| {
            i16::from_le_bytes([all[2 * i], all[2 * i + 1]])
        }))
    }
}
