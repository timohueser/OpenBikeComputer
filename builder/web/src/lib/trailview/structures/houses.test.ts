import { describe, expect, it } from 'vitest';
import type { HouseStyle, Rules } from '../rules/regions';
import { BALCONIES, CONE_ROOF, DORMERS, FLAT_ROOF, FLOWERS, ONION_DOME, SHUTTERS, STYLE_WORDS, styleWords, WOODEN } from './houses';

const style = (own: Partial<HouseStyle>): HouseStyle => ({
    name: 'House', pitch: [30, 40], eave: 0.5, verge: 0.4, hip: 0, timber: 'none', shutters: false, chimneys: 1,
    palette: { render: ['#ffffff'], wood: ['#000000'], roof: ['#000000'], door: ['#000000'], shutter: ['#000000'], plinth: '#102030', chimney: '#000000' }, ...own,
});

describe('the style table of the houses', () => {
    it('packs the flags, the window scale and a list of plinth colours as houses.wgsl reads them', () => {
        const cube = style({ roof: 'flat', windows: 0.75, shutters: true, palette: { ...style({}).palette, plinth: ['#010203', '#040506'] } });
        const church = style({ spire: 'domes', dormers: true, roof: 'cone' });
        const { styles } = styleWords({ styles: [cube, church, style({ balconies: true, flowers: true })], regions: [] } as unknown as Rules);
        const words = (i: number) => styles.subarray(i * STYLE_WORDS, (i + 1) * STYLE_WORDS), f32 = (u: Uint32Array) => new Float32Array(u.buffer, u.byteOffset, u.length);
        expect(words(0)[6]).toBe(SHUTTERS | FLAT_ROOF);
        expect(words(1)[6]).toBe(ONION_DOME | WOODEN | DORMERS | CONE_ROOF);
        expect(words(2)[6]).toBe(BALCONIES | FLOWERS);
        expect(f32(words(0))[9]).toBe(0.75);
        expect(f32(words(2))[9]).toBe(1);
        expect(words(0)[11] >> 25).toBe(7);
        expect(Array.from(words(0).subarray(17, 19))).toEqual([0x030201, 0x060504]);
        expect(words(2)[11] >> 25).toBe(6);
        expect(words(2)[17]).toBe(0x302010);
    });

    it('keeps seven render colours and the lists that follow them within the same style', () => {
        const palette = { ...style({}).palette, render: [...Array<string>(6).fill('#010101'), '#aabbcc'], wood: ['#ccddee'] };
        const { styles } = styleWords({ styles: [style({ palette })], regions: [] } as unknown as Rules);
        expect(Array.from({ length: 6 }, (_, i) => (styles[11] >> (5 * i)) & 31)).toEqual([7, 8, 9, 10, 11, 12]);
        expect(Array.from(styles.subarray(18, 20))).toEqual([0xccbbaa, 0xeeddcc]);
    });
});
