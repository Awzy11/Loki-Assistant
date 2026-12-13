/** Chat photos: shrink a picked or pasted image to at most 1600 px on its long side, as JPEG,
 *  so a 10 MB phone photo goes up as a few hundred KB. Returns a data: URL. */
export const MAX_PHOTOS = 4;

export async function shrinkPhoto(file: Blob, maxSide = 1600): Promise<string> {
  const bmp = await createImageBitmap(file, { imageOrientation: "from-image" });
  const scale = Math.min(1, maxSide / Math.max(bmp.width, bmp.height));
  const w = Math.round(bmp.width * scale), h = Math.round(bmp.height * scale);
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Couldn't read that photo.");
  ctx.fillStyle = "#fff"; // transparent PNGs flatten onto white, not black
  ctx.fillRect(0, 0, w, h);
  ctx.drawImage(bmp, 0, 0, w, h);
  bmp.close();
  return canvas.toDataURL("image/jpeg", 0.85);
}

/** The base64 part of a data: URL (what the chat API takes). */
export const photoData = (dataUrl: string) => dataUrl.slice(dataUrl.indexOf(",") + 1);
