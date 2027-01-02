(url, width, quality) => new Promise((done, fail) => {
  const video = document.createElement("video");
  video.crossOrigin = "anonymous";
  video.muted = true;
  video.preload = "auto";
  video.onerror = () => fail(new Error("unreadable video"));
  video.onloadeddata = () => {
    const length = Number.isFinite(video.duration) ? video.duration : 0;
    video.currentTime = Math.min(1, length / 10);
  };
  video.onseeked = () => {
    const scale = Math.min(1, width / video.videoWidth);
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(video.videoWidth * scale);
    canvas.height = Math.round(video.videoHeight * scale);
    canvas.getContext("2d").drawImage(video, 0, 0, canvas.width, canvas.height);
    done(canvas.toDataURL("image/jpeg", quality));
  };
  video.src = url;
})
