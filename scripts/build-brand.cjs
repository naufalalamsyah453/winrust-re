// Run with Node.js and Inkscape after changing assets/logo.svg.
// All resolutions are rasterized directly from the same vector.
const fs = require('node:fs');
const path = require('node:path');
const {execFileSync} = require('node:child_process');
const root = path.resolve(__dirname, '..');
const sizes = [16, 24, 32, 48, 64, 128, 256];
const header = Buffer.alloc(6 + sizes.length * 16);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(sizes.length, 4);
let offset = header.length;
const frames = sizes.map((size, i) => {
    const png = execFileSync('inkscape', [path.join(root, 'assets/logo.svg'),
        '--export-type=png', '--export-filename=-', '--export-width=' + size,
        '--export-height=' + size]);
    if (png.readUInt32BE(16) !== size || png.readUInt32BE(20) !== size || png[25] !== 6)
        throw Error('Expected RGBA PNG at ' + size);
    const pos = 6 + i * 16;
    header[pos] = header[pos + 1] = size % 256;
    header.writeUInt16LE(1, pos + 4);
    header.writeUInt16LE(32, pos + 6);
    header.writeUInt32LE(png.length, pos + 8);
    header.writeUInt32LE(offset, pos + 12);
    offset += png.length;
    return png;
});
fs.writeFileSync(path.join(root, 'app.ico'), Buffer.concat([header, ...frames]));
fs.writeFileSync(path.join(root, 'assets/logo.png'), frames[sizes.indexOf(128)]);
