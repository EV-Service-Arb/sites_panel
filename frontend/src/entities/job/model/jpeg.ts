/** The longest side a job's photo keeps: enough to read a seal or a serial, under the panel's 1 MiB. */
const MAX_SIDE = 1600;

/** A photo as the panel takes it: re-encoded to JPEG, its longest side at most `MAX_SIDE`, its metadata left behind. */
export async function jpegOf(file: Blob): Promise<Blob> {
  const bitmap = await createImageBitmap(file, { imageOrientation: "from-image" });
  const scale = Math.min(1, MAX_SIDE / Math.max(bitmap.width, bitmap.height));
  const canvas = new OffscreenCanvas(Math.round(bitmap.width * scale), Math.round(bitmap.height * scale));
  const ctx = canvas.getContext("2d");
  if (ctx === null) throw new Error("jpegOf: no 2d context");
  ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  bitmap.close();
  return canvas.convertToBlob({ type: "image/jpeg", quality: 0.85 });
}
