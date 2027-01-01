// Joins pieces of a picture, each with its place and its JPEG file in Base64, and returns the whole as a JPEG file in Base64.
async (width, height, pieces) => {
  const canvas = new OffscreenCanvas(width, height);
  const paper = canvas.getContext('2d');
  for (const [left, top, data] of pieces) {
    const bytes = Uint8Array.from(atob(data), (letter) => letter.charCodeAt(0));
    paper.drawImage(await createImageBitmap(new Blob([bytes], { type: 'image/jpeg' })), left, top);
  }
  const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: 'image/jpeg', quality: 0.85 })).arrayBuffer());
  let text = '';
  for (let at = 0; at < bytes.length; at += 32768) text += String.fromCharCode(...bytes.subarray(at, at + 32768));
  return btoa(text);
}
