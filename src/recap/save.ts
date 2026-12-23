import { savePhonePicture } from "@/platform/androidMedia";

// Where the finished picture goes: a phone's gallery, a place chosen on a computer, or an
// ordinary download when the page is open in a browser.

/** null: the person closed the save dialog, nothing was written */
export async function savePicture(name: string, png: Blob): Promise<"gallery" | "file" | null> {
  const toGallery = await savePhonePicture(name, png);
  if (toGallery) return "gallery";
  if (window.evplayer) return (await window.evplayer.files.savePng(name, new Uint8Array(await png.arrayBuffer()))) ? "file" : null;
  const link = document.createElement("a");
  link.href = URL.createObjectURL(png);
  link.download = name;
  link.click();
  URL.revokeObjectURL(link.href);
  return "file";
}
