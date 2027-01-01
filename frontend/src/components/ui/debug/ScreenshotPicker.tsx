import { useEffect, useRef, useState } from "react";
import GameButton from "../buttons/GameButton";
import CloseButton from "../buttons/CloseButton";

const MAX_FILES = 3;
const MAX_SIZE = 3 * 1024 * 1024;
const FORMATS = ["image/jpeg", "image/png"];

async function validate(file: File) {
  if (!FORMATS.includes(file.type)) {
    throw new Error("Choose a PNG or JPEG screenshot.");
  }
  if (file.size > MAX_SIZE) {
    throw new Error("Each screenshot must be 3 MiB or smaller.");
  }
  const image = new Image();
  image.src = URL.createObjectURL(file);
  try {
    await image.decode().catch(() => {
      throw new Error("This screenshot could not be opened.");
    });
    if (image.naturalWidth * image.naturalHeight > 9_000_000) {
      throw new Error("Screenshots must be 9 megapixels or smaller.");
    }
  } finally {
    URL.revokeObjectURL(image.src);
  }
}

export function useScreenshots() {
  const [files, setFiles] = useState<File[]>([]);
  const [error, setError] = useState("");
  const [checking, setChecking] = useState(false);

  async function add(list: FileList) {
    if (checking) {
      return;
    }
    const selected = Array.from(list);
    if (files.length + selected.length > MAX_FILES) {
      setError("Choose up to 3 screenshots.");
      return;
    }
    setError("");
    setChecking(true);
    try {
      await Promise.all(selected.map(validate));
      setFiles((prev) => [...prev, ...selected]);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Could not open screenshot.");
    } finally {
      setChecking(false);
    }
  }

  function remove(index: number) {
    setError("");
    setFiles((prev) => prev.filter((_, i) => i !== index));
  }

  return { files, error, checking, add, remove };
}

function Thumbnail({ file, index, remove }: { file: File; index: number; remove: () => void }) {
  const [src, setSrc] = useState("");
  useEffect(() => {
    const url = URL.createObjectURL(file);
    setSrc(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  return (
    <div className="relative min-w-0 overflow-hidden border border-white/20 bg-black">
      {src && (
        <img
          className="h-[68px] w-full object-contain compact:h-14"
          src={src}
          alt={`Screenshot ${index + 1}`}
        />
      )}
      <div className="absolute top-0 right-0 bg-black/75">
        <CloseButton onClick={remove} label={`Remove screenshot ${index + 1}`} />
      </div>
    </div>
  );
}

export function ScreenshotPicker({
  screenshots,
}: {
  screenshots: ReturnType<typeof useScreenshots>;
}) {
  const input = useRef<HTMLInputElement>(null);
  const { files, checking, error, add, remove } = screenshots;
  return (
    <div>
      <input
        type="file"
        ref={input}
        multiple
        accept={FORMATS.join(",")}
        aria-label="Choose screenshots"
        className="hidden"
        onChange={(event) => {
          const field = event.currentTarget;
          if (field.files) {
            void add(field.files);
          }
          field.value = "";
        }}
      />
      <div className="flex items-center justify-between gap-2">
        <div>
          <div className="font-orbitron text-xs font-semibold text-white/90">
            Screenshots
            <span className="hidden font-sans text-xs font-normal text-white/60 ml-2 [@media(pointer:fine)]:inline">
              Paste or drop here
            </span>
          </div>
          <div className="mt-0.5 text-xs text-white/65">Up to 3 PNG or JPEG files, 3 MiB each</div>
        </div>
        <GameButton
          size="sm"
          emphasis="secondary"
          className="shrink-0 compact:!min-h-11"
          disabled={checking || files.length >= MAX_FILES}
          onClick={() => input.current?.click()}
          aria-label="Add screenshots"
        >
          {files.length === MAX_FILES ? "3 of 3" : "+ Add"}
        </GameButton>
      </div>
      {files.length > 0 && (
        <div className="mt-2 grid grid-cols-3 gap-2">
          {files.map((file, i) => (
            <Thumbnail file={file} index={i} key={i} remove={() => remove(i)} />
          ))}
        </div>
      )}
      {error && (
        <div role="alert" className="mt-1 text-xs text-red-300">
          {error}
        </div>
      )}
    </div>
  );
}
