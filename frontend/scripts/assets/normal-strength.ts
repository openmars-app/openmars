import sharp from "sharp";
/** Bake glTF normal scale and occlusion strength for stock PBR sampling. */
export async function bakeTextureStrength(
  bytes: Buffer,
  kind: "normal" | "occlusion",
  strength: number,
): Promise<Buffer> {
  const { data, info } = await sharp(bytes)
    .ensureAlpha()
    .raw()
    .toBuffer({ resolveWithObject: true });
  for (let i = 0; i < data.length; i += 4) {
    if (kind === "normal") {
      let x = ((data[i] / 255) * 2 - 1) * strength,
        y = ((data[i + 1] / 255) * 2 - 1) * strength,
        z = (data[i + 2] / 255) * 2 - 1;
      const length = Math.hypot(x, y, z) || 1;
      x /= length;
      y /= length;
      z /= length;
      data[i] = Math.round((x + 1) * 127.5);
      data[i + 1] = Math.round((y + 1) * 127.5);
      data[i + 2] = Math.round((z + 1) * 127.5);
    } else {
      data[i] = Math.round((1 + strength * (data[i] / 255 - 1)) * 255);
    }
  }
  return sharp(data, { raw: info }).png().toBuffer();
}
