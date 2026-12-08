// The web part of Image Preview: the images of a session's file panel, which it shows in place of Gasho's view of them,
// and the images attached in a session's conversation, which Gasho opens in a dialog from their chips (see
// preview.tsx). It needs Gasho's plugin API 1.25: the file viewers of the file panel (1.18) and the attachment viewers.
import { definePlugin } from "@gasho/plugin-sdk";
import { ATTACHED_IMAGE_EXTENSIONS, IMAGE_EXTENSIONS } from "./images";
import { AttachedImage, ImagePreview } from "./preview";
import "./style.css";

export default definePlugin({
  fileViewers: [{ id: "image", extensions: IMAGE_EXTENSIONS, component: ImagePreview }],
  attachmentViewers: [{ id: "image", extensions: ATTACHED_IMAGE_EXTENSIONS, component: AttachedImage }],
});
