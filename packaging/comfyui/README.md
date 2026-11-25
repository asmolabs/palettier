# ComfyUI (Docker / local / réseau) dans Palettier

Palettier se connecte directement à un serveur ComfyUI (par défaut `http://127.0.0.1:8188`, ou l'IP d'une machine GPU sur votre réseau local) pour générer des rendus peints photoréalistes sur vos figurines non peintes tout en conservant les détails de sculpture.

## 1. Lancer ComfyUI avec Docker (zéro installation locale Python)

> **Note importante sur Mac Apple Silicon (24 Go / 32 Go)** : Docker Desktop sur macOS exécute une machine virtuelle Linux qui **n'a pas accès au GPU Apple Silicon (Metal/MPS)** — le conteneur tourne donc en mode **CPU** (`--cpu`). Cela reste 100 % sans installation locale sur votre Mac, mais comptez plusieurs minutes par image sur CPU (alors qu'un ComfyUI natif Metal ou sur PC Linux/NVIDIA prend quelques secondes).

Avec le fichier [compose.yml](file:///Users/lrb/Dev/Asmolabs/palettier/packaging/comfyui/compose.yml) fourni :

```bash
cd packaging/comfyui
docker compose up -d
```

Ouvrez ensuite `http://127.0.0.1:8188` pour vérifier que ComfyUI répond, ou cliquez sur **Tester la connexion ComfyUI** dans **Palettier → Paramètres**.

*(Si vous avez aussi un PC Linux/Windows avec GPU NVIDIA ou un serveur ComfyUI ailleurs sur le réseau, il suffit de mettre son URL dans **Palettier → Paramètres**.)*

## 2. Quel workflow choisir ?

- **FLUX.1 Kontext (24–32 Go)** — `flux_kontext_api.json` :
  - Prend directement la figurine non peinte + l'image de référence + le prompt texte.
  - Nécessite le nœud personnalisé **ComfyUI-GGUF** (`UnetLoaderGGUF`, le chargeur natif `UNETLoader` ne lit pas les `.gguf`) et les fichiers `models/unet/flux1-kontext-dev-Q4_K_M.gguf`, `models/text_encoders/clip_l.safetensors`, `models/text_encoders/t5xxl_fp8_e4m3fn.safetensors`, `models/vae/ae.safetensors`.
  - Le workflow SDXL nécessite **ComfyUI_IPAdapter_plus** (et ses modèles CLIP Vision / IP-Adapter).
  - En cas de refus, Palettier affiche désormais le nœud fautif et le message exact renvoyé par ComfyUI.
- **SDXL + ControlNet Canny + IP-Adapter (plus rapide, surtout en CPU Docker)** — `sdxl_controlnet_ipadapter_api.json` :
  - `ControlNet` verrouille les contours de la sculpture, `IP-Adapter` transfère la palette de l'image de référence.
- **Workflow personnalisé** :
  - Dans ComfyUI : activez *Dev mode Options* → **Save (API Format)** et chargez le `.json` dans **Palettier → Paramètres**.
