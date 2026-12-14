---
license: other
license_name: per-file
license_link: LICENSE.md
tags:
  - onnx
  - on-device
library_name: onnxruntime
---

# plyGround models

These are the ONNX models my apps (Sergi first) download to run their AI tools on the device. Nothing is sent
anywhere: the apps download these files once and run them locally on the user's photos. I only take models whose
licences allow commercial use.

Each file is an unchanged copy of its source, except the five style models (see below). The apps check every file's
size and SHA-256 after download (`SHA256SUMS`).

| File | Tool | Source | Licence |
|---|---|---|---|
| `birefnet_lite_512_fp32.onnx` | background removal | [studioludens/birefnet-lite-512](https://huggingface.co/studioludens/birefnet-lite-512) `onnx/model.onnx` (BiRefNet, ZhengPeng7) | MIT |
| `mobile_sam_encoder.onnx`, `mobile_sam_decoder.onnx` | tap to select | [Acly/MobileSAM](https://huggingface.co/Acly/MobileSAM) (MobileSAM, ChaoningZhang; Segment Anything, Meta) | Apache-2.0 |
| `big_lama.onnx` | object removal | [smile-forge/big-lama-onnx](https://huggingface.co/smile-forge/big-lama-onnx) `inpainter/inpainter.onnx` (LaMa, advimman) | Apache-2.0 |
| `realesr_general_x4v3.onnx` | enhance | [CoderViking/realesr-general-x4v3-onnx](https://huggingface.co/CoderViking/realesr-general-x4v3-onnx) (Real-ESRGAN, xinntao) | BSD-3-Clause |
| `ddcolor_tiny.onnx` | colorize | [animateoldphotosai/ddcolor-tiny-onnx](https://huggingface.co/animateoldphotosai/ddcolor-tiny-onnx) `model.onnx` (DDColor, piddnad) | Apache-2.0 |
| `style_mosaic.onnx`, `style_candy.onnx`, `style_rain-princess.onnx`, `style_udnie.onnx`, `style_pointilism.onnx` | art styles | [onnx/models](https://github.com/onnx/models) `validated/vision/style_transfer/fast_neural_style/model/<style>-9.onnx` (PyTorch examples' fast neural style) | BSD-3-Clause |
| `informative_drawings.onnx` | pencil drawing | [rocca/informative-drawings-line-art-onnx](https://huggingface.co/rocca/informative-drawings-line-art-onnx) (Informative Drawings, carolineec) | MIT |
| `face_detection_yunet_2023mar.onnx` | face finding | [opencv/opencv_zoo](https://github.com/opencv/opencv_zoo) `models/face_detection_yunet/` (YuNet) | MIT |
| `gfpgan_v1.4.onnx` | face restoration | [neurobytemind/GFPGANv1.4.onnx](https://huggingface.co/neurobytemind/GFPGANv1.4.onnx) (GFPGAN, TencentARC) | Apache-2.0 |
| `siglip2_vision_int8.onnx`, `siglip2_text_int8.onnx`, `siglip2_tokenizer.json` | content search | [onnx-community/siglip2-base-patch32-256-ONNX](https://huggingface.co/onnx-community/siglip2-base-patch32-256-ONNX) `onnx/vision_model_int8.onnx`, `onnx/text_model_int8.onnx`, `tokenizer.json` (SigLIP 2, Google) | Apache-2.0 |
| `ppocrv5_mobile_det.onnx` | text recognition (where) | [ilaylow/PP_OCRv5_mobile_onnx](https://huggingface.co/ilaylow/PP_OCRv5_mobile_onnx) `ppocrv5_det.onnx` (PP-OCRv5 mobile det, PaddlePaddle) | Apache-2.0 |
| `ppocrv5_latin_rec.onnx`, `ppocrv5_latin_dict.txt` | text recognition (reading) | [monkt/paddleocr-onnx](https://huggingface.co/monkt/paddleocr-onnx) `languages/latin/rec.onnx`, `languages/latin/dict.txt` (PP-OCRv5 Latin mobile rec, PaddlePaddle) | Apache-2.0 |
| `face_recognition_sface_2021dec.onnx` | people albums | [opencv/opencv_zoo](https://github.com/opencv/opencv_zoo) `models/face_recognition_sface/` (SFace) | Apache-2.0 |
| `skyseg.onnx` | sky replacement | [JianyuanWang/skyseg](https://huggingface.co/JianyuanWang/skyseg) (U²-Net trained for skies, [xiongzhu666/Sky-Segmentation-and-Post-processing](https://github.com/xiongzhu666/Sky-Segmentation-and-Post-processing)) | MIT |

**Changed:** the style models declared their input as 224 × 224 only, though their layers take any size. Their graph
inputs' and outputs' height and width were made symbolic and the inferred intermediate shapes removed
(`scripts/free-onnx-dims.py` in plyGround Gallery's repository); weights and operators are untouched.

**Note on GFPGAN:** its weights are Apache-2.0; the face dataset it was trained on (FFHQ) has non-commercial terms of
its own.
