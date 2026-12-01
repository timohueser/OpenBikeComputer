// Picture work on a page of a headless browser: Node has no image decoder, and the browser tests
// of the web app bring Chromium. A picture goes in and comes out as bytes.

import { createRequire } from 'node:module';

/**
 * Chromium of the web app's browser tests' Playwright, or of one that is installed for every project.
 * Loaded on use: the commands that import this module for its numbers run where Playwright is not.
 */
function chromium() {
    try {
        return createRequire(new URL('../builder/web/tests/browser/package.json', import.meta.url))('@playwright/test').chromium;
    } catch {
        return createRequire(import.meta.url)('playwright').chromium;
    }
}

/** The vertical field of view of the TrailView camera, `VFOV` of frame/camera.ts, and the shape of a shot. */
export const RENDER = { vfov: 60, width: 1920, height: 1200 };
/** Two pictures differ at a pixel when a channel differs by more than this many of 255 levels, at a quarter of the size. */
export const LEVELS = 24;

/**
 * The middle shares of a photograph and of a render that show the same part of the world: each is
 * cut to the narrower field of view of the two, across and down. Both look along one axis.
 */
export function frames(photoAspect, photoVfov, render = RENDER) {
    const half = degrees => Math.tan((degrees * Math.PI) / 360);
    const photoDown = half(photoVfov), photoAcross = photoDown * photoAspect;
    const renderDown = half(render.vfov), renderAcross = renderDown * (render.width / render.height);
    const down = Math.min(photoDown, renderDown), across = Math.min(photoAcross, renderAcross);
    return { photo: { w: across / photoAcross, h: down / photoDown }, render: { w: across / renderAcross, h: down / renderDown } };
}

/** A picture as a data URL, with the type that its first bytes name. */
function data(picture) {
    const type = picture[0] === 0x89 ? 'image/png' : picture[0] === 0xff ? 'image/jpeg' : 'image/webp';
    return `data:${type};base64,${Buffer.from(picture).toString('base64')}`;
}
const bytes = text => new Uint8Array(Buffer.from(text, 'base64'));

/** A page for picture work. Close it when the work is done. */
export async function studio() {
    const browser = await chromium().launch({ executablePath: process.env.OBC_CHROMIUM || undefined });
    const page = await browser.newPage();
    await page.evaluate(() => {
        window.bitmap = async source => createImageBitmap(await (await fetch(source)).blob());
        window.webp = async (canvas, quality) => {
            const buffer = await (await canvas.convertToBlob({ type: 'image/webp', quality })).arrayBuffer();
            let text = '';
            for (const byte of new Uint8Array(buffer)) text += String.fromCharCode(byte);
            return btoa(text);
        };
    });
    return {
        close: () => browser.close(),
        /** The width and the height of a picture. */
        size: picture => page.evaluate(async source => {
            const { width, height } = await window.bitmap(source);
            return { width, height };
        }, data(picture)),
        /** A picture as WebP. */
        webp: async (picture, quality = 0.92) => bytes(await page.evaluate(async ({ source, quality }) => {
            const image = await window.bitmap(source);
            const canvas = new OffscreenCanvas(image.width, image.height);
            canvas.getContext('2d').drawImage(image, 0, 0);
            return window.webp(canvas, quality);
        }, { source: data(picture), quality })),
        /**
         * Two pictures side by side at one height, each cut to the middle share `crop` of its width
         * and height; `roll` turns the left one about its middle, in degrees.
         */
        pair: async (left, right, { leftCrop = { w: 1, h: 1 }, rightCrop = { w: 1, h: 1 }, roll = 0, height = 720 } = {}) => bytes(await page.evaluate(async input => {
            const GAP = 8;
            const sides = await Promise.all([input.left, input.right].map(async side => {
                const image = await window.bitmap(side.source);
                const scale = input.height / (image.height * side.crop.h);
                return { image, scale, width: Math.round(image.width * side.crop.w * scale) };
            }));
            const canvas = new OffscreenCanvas(sides[0].width + GAP + sides[1].width, input.height);
            const context = canvas.getContext('2d');
            context.fillStyle = '#d6d5c8';
            context.fillRect(0, 0, canvas.width, canvas.height);
            let x = 0;
            sides.forEach(({ image, scale, width }, i) => {
                context.save();
                context.beginPath();
                context.rect(x, 0, width, input.height);
                context.clip();
                context.translate(x + width / 2, input.height / 2);
                if (i === 0) context.rotate((-input.roll * Math.PI) / 180);
                context.drawImage(image, (-image.width * scale) / 2, (-image.height * scale) / 2, image.width * scale, image.height * scale);
                context.restore();
                x += width + GAP;
            });
            return window.webp(canvas, 0.86);
        }, { left: { source: data(left), crop: leftCrop }, right: { source: data(right), crop: rightCrop }, roll, height })),
        /** The share of the pixels at which two pictures of one view differ. */
        differ: (a, b) => page.evaluate(async ({ a, b, levels }) => {
            const read = async source => {
                const image = await window.bitmap(source);
                const canvas = new OffscreenCanvas(Math.round(image.width / 4), Math.round(image.height / 4));
                const context = canvas.getContext('2d');
                context.drawImage(image, 0, 0, canvas.width, canvas.height);
                return context.getImageData(0, 0, canvas.width, canvas.height);
            };
            const [one, two] = await Promise.all([read(a), read(b)]);
            if (one.width !== two.width || one.height !== two.height) return 1;
            let differing = 0;
            for (let i = 0; i < one.data.length; i += 4) {
                if (Math.max(Math.abs(one.data[i] - two.data[i]), Math.abs(one.data[i + 1] - two.data[i + 1]), Math.abs(one.data[i + 2] - two.data[i + 2])) > levels) differing++;
            }
            return differing / (one.data.length / 4);
        }, { a: data(a), b: data(b), levels: LEVELS }),
    };
}
