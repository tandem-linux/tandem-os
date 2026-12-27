"""Tk drawing on the UI thread. Keep the displayed image across updates."""
from PIL import Image, ImageTk


def present(photo, scene, size, box=None):
    reuse = photo is not None and (photo.width(), photo.height()) == size
    if reuse and scene.size == size and box is not None:
        x, y, right, bottom = box
        if (right-x)*(bottom-y)*3 < size[0]*size[1]:
            tile = ImageTk.PhotoImage(scene.crop(box))
            photo.tk.call(str(photo), "copy", str(tile), "-to", x, y)
            return photo
    # Scaling the complete scene avoids interpolation seams at the patch edges.
    pic = scene if scene.size == size else scene.resize(size, Image.Resampling.BILINEAR)
    if not reuse:
        return ImageTk.PhotoImage(pic)
    photo.paste(pic)
    return photo
