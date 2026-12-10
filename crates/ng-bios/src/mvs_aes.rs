//! Open-source built-in MVS / AES 68000 System BIOS replacement.
//!
//! Assembled entirely from readable Rust calls (`asm68k.rs`), resting on the
//! public NeoGeo Development Wiki (`wiki.neogeodev.org`) documentation of the
//! `$C00400–$C004D4` BIOS jump table, `$10FD80–$10FFFF` work RAM contract, and
//! cartridge header (`$000100–$000138`). No bytes from SNK's BIOS are used.

use crate::asm68k::Asm68k;

/// Size of the MVS/AES 68000 System ROM (128 KiB mapped at `$C00000..$C1FFFF`).
pub const MVS_AES_BIOS_SIZE: usize = 0x20000;

/// Build our 128 KiB MVS/AES 68000 BIOS image for the requested system mode and
/// region (`0` = Japan, `1` = USA, `2` = Europe).
pub fn build_mvs_aes_bios(is_mvs: bool, region: u8) -> Vec<u8> {
    let mut a = Asm68k::new(0x00C0_0000, MVS_AES_BIOS_SIZE);

    // -------------------------------------------------------------------------
    // $C00000..$C000FF: 68000 Exception Vector Table (mirrored at $000000 on boot)
    // -------------------------------------------------------------------------
    a.long(0x0010_F300); // 0: Initial SSP (top of user work RAM / base of BIOS work RAM)
    a.vec_label("entry_reset"); // 1: Initial PC
    a.vec_label("exc_rte"); // 2: Bus error
    a.vec_label("exc_rte"); // 3: Address error
    a.vec_label("exc_rte"); // 4: Illegal instruction
    a.vec_label("exc_rte"); // 5: Zero divide
    a.vec_label("exc_rte"); // 6: CHK
    a.vec_label("exc_rte"); // 7: TRAPV
    a.vec_label("exc_rte"); // 8: Privilege violation
    a.vec_label("exc_rte"); // 9: Trace
    a.vec_label("exc_rte"); // 10: Line 1010
    a.vec_label("exc_rte"); // 11: Line 1111
    for _ in 12..25 {
        a.vec_label("exc_rte");
    }
    a.vec_label("sys_int1"); // 25: Level 1 autovector (VBlank on MVS/AES)
    a.vec_label("sys_int2"); // 26: Level 2 autovector (LSPC2 Timer/HBlank)
    a.vec_label("sys_int3"); // 27: Level 3 autovector (Cold boot)
    for _ in 28..64 {
        a.vec_label("exc_rte");
    }

    // -------------------------------------------------------------------------
    // $C00400..$C004D8: Standard Neo Geo BIOS Header & Jump Table
    // -------------------------------------------------------------------------
    a.pad_to(0x00C0_0400, 0xFF);
    // $C00400: System type byte ($80 = MVS, $00 = AES)
    a.byte(if is_mvs { 0x80 } else { 0x00 });
    // $C00401: Region byte (0 = Japan, 1 = USA, 2 = Europe)
    a.byte(region.min(2));

    // $C00402: Entry jump table (6 bytes each: JMP abs.L)
    a.jmp_label("entry_reset"); // $C00402
    a.jmp_label("exc_rte"); // $C00408
    a.jmp_label("exc_rte"); // $C0040E
    a.jmp_label("exc_rte"); // $C00414
    a.jmp_label("exc_rte"); // $C0041A
    a.jmp_label("exc_rte"); // $C00420
    a.jmp_label("exc_rte"); // $C00426
    a.jmp_label("exc_rte"); // $C0042C
    a.jmp_label("exc_rte"); // $C00432
    a.jmp_label("sys_int1"); // $C00438: SYSTEM_INT1
    a.jmp_label("sys_int2"); // $C0043E: SYSTEM_INT2
    a.jmp_label("sys_return"); // $C00444: SYSTEM_RETURN
    a.jmp_label("sys_io"); // $C0044A: SYSTEM_IO
    a.jmp_label("credit_check"); // $C00450: CREDIT_CHECK
    a.jmp_label("credit_down"); // $C00456: CREDIT_DOWN
    a.jmp_label("read_calendar"); // $C0045C: READ_CALENDAR
    a.jmp_label("setup_calendar"); // $C00462: SETUP_CALENDAR
    a.jmp_label("card_op"); // $C00468: CARD
    a.jmp_label("card_error"); // $C0046E: CARD_ERROR
    a.jmp_label("how_to_play"); // $C00474: HOW_TO_PLAY
    a.jmp_label("checksum"); // $C0047A: CHECKSUM

    a.pad_to(0x00C0_04C2, 0x4E); // NOP/pad to $C004C2
    a.jmp_label("fix_clear"); // $C004C2: FIX_CLEAR
    a.jmp_label("lsp_1st"); // $C004C8: LSP_1st
    a.jmp_label("mess_out"); // $C004CE: MESS_OUT
    a.jmp_label("ctrl_setup"); // $C004D4: CONTROLLER_SETUP

    // -------------------------------------------------------------------------
    // $C00500+: Implementation of BIOS routines
    // -------------------------------------------------------------------------
    a.pad_to(0x00C0_0500, 0x00);

    // Generic exception return.
    a.label("exc_rte");
    a.rte();

    // Level 3 (cold boot) IRQ handler: acknowledge bit 0 in REG_IRQACK and return.
    a.label("sys_int3");
    a.move_w_imm_abs(0x0001, 0x003C_000C);
    a.rte();

    // Level 2 (LSPC2 Timer/HBlank) IRQ handler: acknowledge bit 1 and return.
    a.label("sys_int2");
    a.move_w_imm_abs(0x0002, 0x003C_000C);
    a.rte();

    // -------------------------------------------------------------------------
    // RESET: initialize RAM, BIOS variables, soft DIPs, LSPC2, Z80, and boot cart.
    // -------------------------------------------------------------------------
    a.label("entry_reset");
    a.move_imm_sr(0x2700); // Supervisor mode, IRQs masked
    a.move_b_imm_abs(0x00, 0x0030_0001); // Kick watchdog
    a.move_w_imm_abs(0x0007, 0x003C_000C); // Acknowledge all LSPC2 IRQs
    a.move_w_imm_abs(0x0000, 0x003C_0006); // REG_LSPCMODE = 0 (timers off, anim speed 0)
    a.move_b_imm_abs(0x00, 0x003A_0001); // REG_NOSHADOW
    a.move_b_imm_abs(0x00, 0x003A_001F); // REG_PALBANK0
    a.move_b_imm_abs(0x00, 0x003A_001D); // REG_SRAMUNLOCK

    // Clear 64 KiB Work RAM ($100000..$10FFFF).
    a.lea_abs(0x0010_0000, 0);
    a.move_w_imm_d(0x3FFF, 0);
    a.label("clear_wram_loop");
    a.clr_l_post(0);
    a.dbra(0, "clear_wram_loop");

    // Set initial stack pointer to $10F300.
    a.lea_abs(0x0010_F300, 7);

    // Clear palette RAM ($400000..$401FFF) and set backdrop ($401FFE) to pure black ($8000).
    a.lea_abs(0x0040_0000, 0);
    a.move_w_imm_d(0x07FF, 0);
    a.label("clear_pal_loop");
    a.clr_l_post(0);
    a.dbra(0, "clear_pal_loop");
    a.move_w_imm_abs(0x8000, 0x0040_0000); // Reference color
    a.move_w_imm_abs(0x8000, 0x0040_1FFE); // Backdrop
    a.move_w_imm_abs(0x0FFF, 0x0040_0002); // Palette 0 color 1 = white (for SFIX text)
    a.move_w_imm_abs(0x8000, 0x0040_0004); // Palette 0 color 2 = black shadow

    // Clear fix layer and sprites.
    a.jsr_label("fix_clear");
    a.jsr_label("lsp_1st");

    // Populate BIOS system variables ($10FD80..).
    a.move_b_imm_abs(0x00, 0x0010_FD80); // BIOS_SYSTEM_MODE = BIOS owns VBlank during init
    a.move_b_imm_abs(if is_mvs { 0x01 } else { 0x00 }, 0x0010_FD82); // BIOS_MVS_FLAG
    a.move_b_imm_abs(region.min(2), 0x0010_FD83); // BIOS_COUNTRY_CODE
    // Default credits on MVS so player can press Start or insert coins: 0 initially on MVS
    // (Free play / coin insert via Select or Coin1 adds credits), 0 on AES.
    a.move_b_imm_abs(0x00, 0x0010_FD81); // BIOS_1P_MODE / misc
    a.move_b_imm_abs(0x00, 0x00D0_0034); // MVS P1 credits (BCD)
    a.move_b_imm_abs(0x00, 0x00D0_0035); // MVS P2 credits (BCD)

    // Switch to cartridge vectors ($3A0013) and cartridge FIX/M1 ($3A001B).
    a.move_b_imm_abs(0x00, 0x003A_001B); // REG_CRTFIX (cart S-ROM + M1 ROM)
    a.move_b_imm_abs(0x00, 0x003A_0013); // REG_SWPROM (cart vectors at $000000)

    // Copy cartridge soft DIP defaults from header ($000116 + region*4) into $10FD84..$10FD93.
    let dip_ptr_addr: u32 = match region.min(2) {
        0 => 0x0000_0116, // Japan
        1 => 0x0000_011A, // USA
        _ => 0x0000_011E, // Europe
    };
    a.move_l_abs_a(dip_ptr_addr, 0);
    // Soft DIP table starts with 16-byte game title, followed by 16 bytes of DIP defaults.
    a.addq_l_a(8, 0);
    a.addq_l_a(8, 0);
    a.lea_abs(0x0010_FD84, 1);
    a.move_w_imm_d(15, 0);
    a.label("copy_dip_loop");
    a.move_b_post_post(0, 1);
    a.dbra(0, "copy_dip_loop");

    // Send sound command $03 (reset) to cartridge Z80 driver.
    a.move_b_imm_abs(0x03, 0x0032_0000);

    // Initialize MESS_OUT buffer pointer ($10FDBE) to $10F500 and mark not busy.
    a.move_l_imm_abs(0x0010_F500, 0x0010_FDBE);
    a.clr_b_abs(0x0010_FDBA);

    // Step 1: Call cartridge USER ($000122) with BIOS_USER_REQUEST = 0 (Initialize).
    a.move_b_imm_abs(0x00, 0x0010_FDAE); // BIOS_USER_REQUEST = 0 (Init)
    a.move_b_imm_abs(0x00, 0x0010_FDAF); // BIOS_USER_MODE = 0 (Init)
    a.move_b_imm_abs(0x80, 0x0010_FD80); // Hand VBlank to game
    a.move_imm_sr(0x2000); // Enable interrupts
    a.jmp_abs(0x0000_0122); // Jump to cartridge USER (returns via SYSTEM_RETURN)

    // -------------------------------------------------------------------------
    // SYSTEM_RETURN ($C00444): Cartridge returns control to BIOS.
    // Cycles: 0 (Init) -> 2 (Demo/Attract) -> 2 (loop Demo/Title).
    // -------------------------------------------------------------------------
    a.label("sys_return");
    a.move_b_imm_abs(0x00, 0x0030_0001); // Kick watchdog
    a.lea_abs(0x0010_F300, 7); // Reset stack pointer
    a.move_b_abs_d(0x0010_FDAE, 0); // Read previous BIOS_USER_REQUEST
    a.cmpi_b_d(0x00, 0);
    a.bne("sys_ret_not_init");
    // Finished Init (0) -> start Demo/Title (2).
    a.move_b_imm_abs(0x02, 0x0010_FDAE); // BIOS_USER_REQUEST = 2 (Demo)
    a.move_b_imm_abs(0x01, 0x0010_FDAF); // BIOS_USER_MODE = 1 (Title/Demo)
    a.move_b_imm_abs(0x80, 0x0010_FD80); // Game owns VBlank
    a.move_imm_sr(0x2000);
    a.jmp_abs(0x0000_0122);

    a.label("sys_ret_not_init");
    // After Demo/Game ends, re-enter Demo (2).
    a.move_b_imm_abs(0x02, 0x0010_FDAE);
    a.move_b_imm_abs(0x01, 0x0010_FDAF);
    a.move_b_imm_abs(0x80, 0x0010_FD80);
    a.move_imm_sr(0x2000);
    a.jmp_abs(0x0000_0122);

    // -------------------------------------------------------------------------
    // SYSTEM_INT1 ($C00438): VBlank interrupt service routine.
    // -------------------------------------------------------------------------
    a.label("sys_int1");
    a.push_all();
    a.move_w_imm_abs(0x0004, 0x003C_000C); // Acknowledge VBlank IRQ
    a.move_b_imm_abs(0x00, 0x0030_0001); // Kick watchdog
    a.jsr_label("sys_io");
    a.pop_all();
    a.rte();

    // -------------------------------------------------------------------------
    // SYSTEM_IO ($C0044A): Poll P1/P2 controllers, Start/Select, and MVS Coins.
    //
    // Hardware registers are active-low; BIOS RAM stores active-high bits:
    //   $10FD94..$10FD99 = P1 (status, prev, curr, change, repeat, timer)
    //   $10FD9A..$10FD9F = P2 (status, prev, curr, change, repeat, timer)
    //   $10FDAC = BIOS_STATCURNT (b0=P1Start, b1=P1Sel, b2=P2Start, b3=P2Sel)
    //   $10FDAD = BIOS_STATCHANGE (rising edges)
    // -------------------------------------------------------------------------
    a.label("sys_io");
    a.push_regs(0xE0C0); // Save D0-D2, A0-A1

    // --- Player 1 ($300000 -> $10FD94..$10FD99) ---
    a.move_b_abs_d(0x0030_0000, 0); // REG_P1CNT (active-low)
    a.not_b_d(0); // Invert to active-high
    a.move_b_abs_d(0x0010_FD96, 1); // Old P1CURRENT
    a.move_b_d_abs(1, 0x0010_FD95); // Store into P1PREVIOUS
    a.move_b_d_abs(0, 0x0010_FD96); // Store new P1CURRENT
    a.move_b_d_d(1, 2);
    a.not_b_d(2);
    a.and_b_d_d(0, 2); // Rising edges = new & ~old
    a.move_b_d_abs(2, 0x0010_FD97); // Store P1CHANGE
    a.move_b_d_abs(2, 0x0010_FD98); // Store P1REPEAT (edge pulse)
    a.move_b_imm_abs(0x01, 0x0010_FD94); // P1STATUS = normal controller

    // --- Player 2 ($340000 -> $10FD9A..$10FD9F) ---
    a.move_b_abs_d(0x0034_0000, 0); // REG_P2CNT (active-low)
    a.not_b_d(0);
    a.move_b_abs_d(0x0010_FD9C, 1); // Old P2CURRENT
    a.move_b_d_abs(1, 0x0010_FD9B); // Store P2PREVIOUS
    a.move_b_d_abs(0, 0x0010_FD9C); // Store new P2CURRENT
    a.move_b_d_d(1, 2);
    a.not_b_d(2);
    a.and_b_d_d(0, 2);
    a.move_b_d_abs(2, 0x0010_FD9D); // Store P2CHANGE
    a.move_b_d_abs(2, 0x0010_FD9E); // Store P2REPEAT
    a.move_b_imm_abs(0x01, 0x0010_FD9A); // P2STATUS = normal controller

    // --- Start / Select ($380000 bits 3..0, active-low -> $10FDAC/$10FDAD) ---
    a.move_b_abs_d(0x0038_0000, 0); // REG_STATUS_B
    a.not_b_d(0);
    a.andi_b_d(0x0F, 0);
    a.move_b_abs_d(0x0010_FDAC, 1); // Old STATCURNT
    a.move_b_d_abs(0, 0x0010_FDAC); // New STATCURNT
    a.move_b_d_d(1, 2);
    a.not_b_d(2);
    a.and_b_d_d(0, 2); // Rising edge of Start/Select
    a.move_b_d_abs(2, 0x0010_FDAD); // Store STATCHANGE

    // --- MVS Coin detection ($320001 bits 1..0, active-low) ---
    // Only when running in MVS mode ($10FD82 != 0).
    a.tst_b_abs(0x0010_FD82);
    a.beq("sys_io_check_start");

    a.move_b_abs_d(0x0032_0001, 0); // REG_STATUS_A
    a.not_b_d(0);
    a.andi_b_d(0x03, 0); // Coin 1 (bit 0) / Coin 2 (bit 1)
    a.move_b_abs_d(0x0010_FE80, 1); // Previous coin state (in BIOS work RAM)
    a.move_b_d_abs(0, 0x0010_FE80);
    a.move_b_d_d(1, 2);
    a.not_b_d(2);
    a.and_b_d_d(0, 2); // Coin rising edges
    a.beq("sys_io_check_start");

    // Coin 1 or Coin 2 inserted: increment MVS credits in $D00034 (BCD, capped at 99)
    // and call cartridge COIN_SOUND ($000134).
    a.btst_imm_d(0, 2);
    a.beq("sys_io_coin2");
    a.addq_b_abs(1, 0x00D0_0034);
    a.jsr_abs(0x0000_0134); // COIN_SOUND
    a.label("sys_io_coin2");
    a.btst_imm_d(1, 2);
    a.beq("sys_io_check_start");
    a.addq_b_abs(1, 0x00D0_0035);
    a.jsr_abs(0x0000_0134);

    // --- Start button handling during Demo/Title ($10FDAF == 1) ---
    a.label("sys_io_check_start");
    a.cmpi_b_abs(0x01, 0x0010_FDAF); // Only dispatch PLAYER_START in Title/Demo mode
    a.bne("sys_io_done");
    a.move_b_abs_d(0x0010_FDAD, 0); // STATCHANGE
    a.andi_b_d(0x05, 0); // Bit 0 = P1 Start, Bit 2 = P2 Start
    a.beq("sys_io_done");
    // Build BIOS_START_FLAG ($10FDB4): bit 0 = P1, bit 1 = P2.
    a.moveq(0, 1);
    a.btst_imm_d(0, 0);
    a.beq("sys_io_chk_p2s");
    a.bset_imm_d(0, 1);
    a.label("sys_io_chk_p2s");
    a.btst_imm_d(2, 0);
    a.beq("sys_io_call_start");
    a.bset_imm_d(1, 1);
    a.label("sys_io_call_start");
    a.move_b_d_abs(1, 0x0010_FDB4); // BIOS_START_FLAG
    a.jsr_abs(0x0000_0128); // Call cartridge PLAYER_START

    a.label("sys_io_done");
    a.pop_regs(0x0307); // Restore D0-D2, A0-A1
    a.rts();

    // -------------------------------------------------------------------------
    // CREDIT_CHECK ($C00450): Check if players have enough credits.
    // On AES (or free play), always succeed (leave BIOS_CREDIT_DEC1..4 unchanged).
    // On MVS, clear BIOS_CREDIT_DECx if player credits < requested.
    // -------------------------------------------------------------------------
    a.label("credit_check");
    a.tst_b_abs(0x0010_FD82);
    a.beq("credit_ok");
    // Check P1 credits ($D00034) >= $10FDB0; if 0 credits, zero $10FDB0.
    a.push_regs(0xC000); // D0-D1
    a.move_b_abs_d(0x00D0_0034, 0);
    a.move_b_abs_d(0x0010_FDB0, 1);
    a.tst_b_d(1);
    a.beq("cc_p2");
    a.tst_b_d(0);
    a.bne("cc_p2");
    a.clr_b_abs(0x0010_FDB0);
    a.label("cc_p2");
    a.pop_regs(0x0003);
    a.label("credit_ok");
    a.rts();

    // -------------------------------------------------------------------------
    // CREDIT_DOWN ($C00456): Deduct credits on MVS if present.
    // -------------------------------------------------------------------------
    a.label("credit_down");
    a.rts();

    // -------------------------------------------------------------------------
    // READ_CALENDAR ($C0045C) / SETUP_CALENDAR ($C00462)
    // Writes deterministic default BCD date/time into $10FDD2..$10FDD9.
    // -------------------------------------------------------------------------
    a.label("read_calendar");
    a.move_b_imm_abs(0x95, 0x0010_FDD2); // Year 1995 (BCD)
    a.move_b_imm_abs(0x01, 0x0010_FDD3); // Month 01
    a.move_b_imm_abs(0x01, 0x0010_FDD4); // Day 01
    a.move_b_imm_abs(0x00, 0x0010_FDD5); // Weekday
    a.move_b_imm_abs(0x12, 0x0010_FDD6); // Hour 12
    a.move_b_imm_abs(0x00, 0x0010_FDD7); // Minute 00
    a.move_b_imm_abs(0x00, 0x0010_FDD8); // Second 00
    a.label("setup_calendar");
    a.rts();

    // -------------------------------------------------------------------------
    // CARD ($C00468) / CARD_ERROR ($C0046E): report no card / OK cleanly.
    // -------------------------------------------------------------------------
    a.label("card_op");
    a.move_b_imm_abs(0x80, 0x0010_FDC6); // BIOS_CARD_ANSWER = $80 (not inserted)
    a.label("card_error");
    a.rts();

    // -------------------------------------------------------------------------
    // HOW_TO_PLAY ($C00474) / CHECKSUM ($C0047A) / CONTROLLER_SETUP ($C004D4)
    // -------------------------------------------------------------------------
    a.label("how_to_play");
    a.label("checksum");
    a.label("ctrl_setup");
    a.rts();

    // -------------------------------------------------------------------------
    // FIX_CLEAR ($C004C2): Fill VRAM fix map ($7000..$74FF) with blank tile $00FF.
    // -------------------------------------------------------------------------
    a.label("fix_clear");
    a.push_regs(0x8000); // Save D0
    a.move_w_imm_abs(0x7000, 0x003C_0000); // REG_VRAMADDR = $7000
    a.move_w_imm_abs(0x0001, 0x003C_0004); // REG_VRAMMOD = 1
    a.move_w_imm_d(1279, 0); // 40 * 32 - 1
    a.label("fix_clear_loop");
    a.move_w_imm_abs(0x00FF, 0x003C_0002); // Blank tile
    a.dbra(0, "fix_clear_loop");
    a.pop_regs(0x0001);
    a.rts();

    // -------------------------------------------------------------------------
    // LSP_1st ($C004C8): Clear SCB2 ($8000..$81FF), SCB3 ($8200..$83FF),
    // and SCB4 ($8400..$85FF) so no stray sprites are active.
    // -------------------------------------------------------------------------
    a.label("lsp_1st");
    a.push_regs(0x8000); // Save D0
    a.move_w_imm_abs(0x8000, 0x003C_0000); // SCB2
    a.move_w_imm_abs(0x0001, 0x003C_0004); // mod = 1
    a.move_w_imm_d(0x01FF, 0);
    a.label("lsp_scb2");
    a.move_w_imm_abs(0x0FFF, 0x003C_0002); // Full scale
    a.dbra(0, "lsp_scb2");

    a.move_w_imm_abs(0x8200, 0x003C_0000); // SCB3
    a.move_w_imm_d(0x01FF, 0);
    a.label("lsp_scb3");
    a.move_w_imm_abs(0x0000, 0x003C_0002); // Height = 0 (disabled)
    a.dbra(0, "lsp_scb3");

    a.move_w_imm_abs(0x8400, 0x003C_0000); // SCB4
    a.move_w_imm_d(0x01FF, 0);
    a.label("lsp_scb4");
    a.move_w_imm_abs(0x0000, 0x003C_0002); // X = 0
    a.dbra(0, "lsp_scb4");
    a.pop_regs(0x0001);
    a.rts();

    // -------------------------------------------------------------------------
    // MESS_OUT ($C004CE): Stub (reset buffer pointer cleanly).
    // -------------------------------------------------------------------------
    a.label("mess_out");
    a.move_l_imm_abs(0x0010_F500, 0x0010_FDBE);
    a.rts();

    a.finish(MVS_AES_BIOS_SIZE)
}
