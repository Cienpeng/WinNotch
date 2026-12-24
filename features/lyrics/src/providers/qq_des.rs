pub(crate) const QQ_KEY: &[u8; 24] = b"!@#)(*$%123ZXC!@!@#)(NHL";
pub(crate) const MODE_DECRYPT: u8 = 0;
#[cfg(test)]
pub(crate) const MODE_ENCRYPT: u8 = 1;

const SBOXES: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9,
        1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 15, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10,
        10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

const F_P_BITS: [u32; 32] = [
    15, 6, 19, 20, 28, 11, 27, 16, 0, 14, 22, 25, 4, 17, 30, 9, 1, 7, 23, 13, 31, 26, 2, 8, 18, 12,
    29, 5, 21, 10, 3, 24,
];

#[inline]
fn bit_num(a: &[u8], b: usize, c: u32) -> u32 {
    let idx = (b / 32) * 4 + 3 - ((b % 32) / 8);
    u32::from((a[idx] >> (7 - (b % 8))) & 0x01) << c
}

#[inline]
fn bit_num_intr(a: u32, b: u32, c: u32) -> u8 {
    (((a >> (31 - b)) & 0x0000_0001) << c) as u8
}

#[inline]
fn bit_num_intl(a: u32, b: u32, c: u32) -> u32 {
    (a.wrapping_shl(b) & 0x8000_0000) >> c
}

#[inline]
fn sbox_bit(a: u8) -> usize {
    usize::from((a & 0x20) | ((a & 0x1f) >> 1) | ((a & 0x01) << 4))
}

fn key_schedule(key: &[u8], schedule: &mut [[u8; 6]; 16], mode: u8) {
    const KEY_RND_SHIFT: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
    const KEY_PERM_C: [usize; 28] = [
        56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2,
        59, 51, 43, 35,
    ];
    const KEY_PERM_D: [usize; 28] = [
        62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12,
        4, 27, 19, 11, 3,
    ];
    const KEY_COMP: [u32; 48] = [
        13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1, 40,
        51, 30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
    ];

    let mut c = 0u32;
    for (i, &perm) in KEY_PERM_C.iter().enumerate() {
        c |= bit_num(key, perm, (31 - i) as u32);
    }
    let mut d = 0u32;
    for (i, &perm) in KEY_PERM_D.iter().enumerate() {
        d |= bit_num(key, perm, (31 - i) as u32);
    }

    for (i, &shift) in KEY_RND_SHIFT.iter().enumerate() {
        c = ((c << shift) | (c >> (28 - shift))) & 0xffff_fff0;
        d = ((d << shift) | (d >> (28 - shift))) & 0xffff_fff0;
        let slot = if mode == MODE_DECRYPT { 15 - i } else { i };
        schedule[slot] = [0; 6];
        for (j, &comp) in KEY_COMP.iter().enumerate() {
            let src = if j < 24 { c } else { d };
            let bit = if j < 24 { comp } else { comp - 27 };
            schedule[slot][j / 8] |= bit_num_intr(src, bit, (7 - (j % 8)) as u32);
        }
    }
}

fn des_f(state: u32, key: &[u8; 6]) -> u32 {
    let t1 = bit_num_intl(state, 31, 0)
        | ((state & 0xf000_0000) >> 1)
        | bit_num_intl(state, 4, 5)
        | bit_num_intl(state, 3, 6)
        | ((state & 0x0f00_0000) >> 3)
        | bit_num_intl(state, 8, 11)
        | bit_num_intl(state, 7, 12)
        | ((state & 0x00f0_0000) >> 5)
        | bit_num_intl(state, 12, 17)
        | bit_num_intl(state, 11, 18)
        | ((state & 0x000f_0000) >> 7)
        | bit_num_intl(state, 16, 23);
    let t2 = bit_num_intl(state, 15, 0)
        | ((state & 0x0000_f000) << 15)
        | bit_num_intl(state, 20, 5)
        | bit_num_intl(state, 19, 6)
        | ((state & 0x0000_0f00) << 13)
        | bit_num_intl(state, 24, 11)
        | bit_num_intl(state, 23, 12)
        | ((state & 0x0000_00f0) << 11)
        | bit_num_intl(state, 28, 17)
        | bit_num_intl(state, 27, 18)
        | ((state & 0x0000_000f) << 9)
        | bit_num_intl(state, 0, 23);

    let lrg = [
        ((t1 >> 24) & 0xff) as u8 ^ key[0],
        ((t1 >> 16) & 0xff) as u8 ^ key[1],
        ((t1 >> 8) & 0xff) as u8 ^ key[2],
        ((t2 >> 24) & 0xff) as u8 ^ key[3],
        ((t2 >> 16) & 0xff) as u8 ^ key[4],
        ((t2 >> 8) & 0xff) as u8 ^ key[5],
    ];

    let s = (u32::from(SBOXES[0][sbox_bit(lrg[0] >> 2)]) << 28)
        | (u32::from(SBOXES[1][sbox_bit(((lrg[0] & 0x03) << 4) | (lrg[1] >> 4))]) << 24)
        | (u32::from(SBOXES[2][sbox_bit(((lrg[1] & 0x0f) << 2) | (lrg[2] >> 6))]) << 20)
        | (u32::from(SBOXES[3][sbox_bit(lrg[2] & 0x3f)]) << 16)
        | (u32::from(SBOXES[4][sbox_bit(lrg[3] >> 2)]) << 12)
        | (u32::from(SBOXES[5][sbox_bit(((lrg[3] & 0x03) << 4) | (lrg[4] >> 4))]) << 8)
        | (u32::from(SBOXES[6][sbox_bit(((lrg[4] & 0x0f) << 2) | (lrg[5] >> 6))]) << 4)
        | u32::from(SBOXES[7][sbox_bit(lrg[5] & 0x3f)]);

    F_P_BITS.iter().enumerate().fold(0u32, |acc, (dst, &src)| {
        acc | bit_num_intl(s, src, dst as u32)
    })
}

fn des_crypt(input: &[u8], output: &mut [u8], key: &[[u8; 6]; 16]) {
    const IP0: [usize; 32] = [
        57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61, 53, 45, 37, 29, 21, 13, 5,
        63, 55, 47, 39, 31, 23, 15, 7,
    ];
    const IP1: [usize; 32] = [
        56, 48, 40, 32, 24, 16, 8, 0, 58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4,
        62, 54, 46, 38, 30, 22, 14, 6,
    ];
    let mut s0 = 0u32;
    let mut s1 = 0u32;
    for (i, (&b0, &b1)) in IP0.iter().zip(IP1.iter()).enumerate() {
        let shift = (31 - i) as u32;
        s0 |= bit_num(input, b0, shift);
        s1 |= bit_num(input, b1, shift);
    }
    for round_key in key.iter().take(15) {
        let t = s1;
        s1 = des_f(s1, round_key) ^ s0;
        s0 = t;
    }
    s0 ^= des_f(s1, &key[15]);

    for (out_idx, bit_pos) in [
        (3, 7),
        (2, 6),
        (1, 5),
        (0, 4),
        (7, 3),
        (6, 2),
        (5, 1),
        (4, 0),
    ] {
        output[out_idx] = bit_num_intr(s1, bit_pos, 7)
            | bit_num_intr(s0, bit_pos, 6)
            | bit_num_intr(s1, bit_pos + 8, 5)
            | bit_num_intr(s0, bit_pos + 8, 4)
            | bit_num_intr(s1, bit_pos + 16, 3)
            | bit_num_intr(s0, bit_pos + 16, 2)
            | bit_num_intr(s1, bit_pos + 24, 1)
            | bit_num_intr(s0, bit_pos + 24, 0);
    }
}

pub(crate) fn triple_des_key_setup(key: &[u8; 24], schedule: &mut [[[u8; 6]; 16]; 3], mode: u8) {
    #[cfg(test)]
    if mode == MODE_ENCRYPT {
        key_schedule(&key[0..8], &mut schedule[0], MODE_ENCRYPT);
        key_schedule(&key[8..16], &mut schedule[1], MODE_DECRYPT);
        key_schedule(&key[16..24], &mut schedule[2], MODE_ENCRYPT);
        return;
    }
    let _ = mode;
    key_schedule(&key[0..8], &mut schedule[2], MODE_DECRYPT);
    key_schedule(&key[8..16], &mut schedule[1], 1);
    key_schedule(&key[16..24], &mut schedule[0], MODE_DECRYPT);
}

pub(crate) fn triple_des_crypt(input: &[u8], output: &mut [u8], schedule: &[[[u8; 6]; 16]; 3]) {
    let mut buf = [0u8; 8];
    des_crypt(input, &mut buf, &schedule[0]);
    let mut buf2 = [0u8; 8];
    des_crypt(&buf, &mut buf2, &schedule[1]);
    des_crypt(&buf2, output, &schedule[2]);
}
