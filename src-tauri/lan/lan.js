const state = {
  videos: [],
  tags: [],
  query: "",
  filterType: "all",
  filterTagId: null,
  sort: "created-desc",
  queue: [],
  queueIndex: -1,
  autoplay: true,
  playRecorded: false,
  hasLoaded: false,
  loading: false,
};

const searchInput = document.getElementById("search-input");
const sortSelect = document.getElementById("sort-select");
const filterAll = document.getElementById("filter-all");
const filterFavorite = document.getElementById("filter-favorite");
const tagFilters = document.getElementById("tag-filters");
const videoGrid = document.getElementById("video-grid");
const videoCount = document.getElementById("video-count");
const loadingState = document.getElementById("loading-state");
const emptyState = document.getElementById("empty-state");
const emptyMessage = document.getElementById("empty-message");
const errorState = document.getElementById("error-state");
const errorMessage = document.getElementById("error-message");
const retryButton = document.getElementById("retry-button");
const refreshButton = document.getElementById("refresh-button");

const libraryView = document.getElementById("library-view");
const playerView = document.getElementById("player-view");
const playerStage = document.getElementById("player-stage");
const player = document.getElementById("player");
const playerTitle = document.getElementById("player-title");
const playerSub = document.getElementById("player-sub");
const playerError = document.getElementById("player-error");
const backButton = document.getElementById("back-button");
const prevButton = document.getElementById("prev-button");
const nextButton = document.getElementById("next-button");
const queuePosition = document.getElementById("queue-position");
const autoplayToggle = document.getElementById("autoplay-toggle");

function tagName(tagId) {
  const tag = state.tags.find((entry) => entry.id === tagId);
  return tag ? tag.name : "";
}

function tagNames(video) {
  return video.tagIds.map(tagName).filter(Boolean);
}

function findVideo(videoId) {
  return state.videos.find((video) => video.id === videoId) || null;
}

function formatBytes(size) {
  if (!Number.isFinite(size) || size <= 0) {
    return "0 B";
  }

  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = size;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < units.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }

  const rounded = value >= 10 || unitIndex === 0 ? Math.round(value) : Math.round(value * 10) / 10;
  return `${rounded} ${units[unitIndex]}`;
}

function toneFor(videoId) {
  let hash = 0;
  for (let index = 0; index < videoId.length; index += 1) {
    hash = (hash * 31 + videoId.charCodeAt(index)) % 100000;
  }
  return hash % 6;
}

function getFilteredVideos() {
  const query = state.query.trim().toLowerCase();

  return state.videos.filter((video) => {
    if (state.filterType === "favorite" && !video.isFavorite) {
      return false;
    }
    if (state.filterType === "tag" && !video.tagIds.includes(state.filterTagId)) {
      return false;
    }
    if (!query) {
      return true;
    }

    const haystack = `${video.title} ${tagNames(video).join(" ")}`.toLowerCase();
    return haystack.includes(query);
  });
}

function getVisibleVideos() {
  const videos = getFilteredVideos().slice();
  const collator = new Intl.Collator("zh-Hans-CN", { sensitivity: "base" });

  videos.sort((left, right) => {
    switch (state.sort) {
      case "created-asc":
        return left.createdAt - right.createdAt;
      case "title-asc":
        return collator.compare(left.title, right.title);
      case "title-desc":
        return collator.compare(right.title, left.title);
      case "play-count-desc":
        return right.playCount - left.playCount;
      case "play-count-asc":
        return left.playCount - right.playCount;
      case "created-desc":
      default:
        return right.createdAt - left.createdAt;
    }
  });

  return videos;
}

function updateFilterControls() {
  filterAll.classList.toggle("is-active", state.filterType === "all");
  filterFavorite.classList.toggle("is-active", state.filterType === "favorite");

  const tagButtons = tagFilters.querySelectorAll("[data-tag-id]");
  tagButtons.forEach((button) => {
    const isActive =
      state.filterType === "tag" && button.dataset.tagId === state.filterTagId;
    button.classList.toggle("is-active", isActive);
    button.setAttribute("aria-pressed", String(isActive));
  });
}

function renderTagFilters() {
  tagFilters.textContent = "";

  state.tags.forEach((tag) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "tag-chip";
    button.dataset.tagId = tag.id;
    button.textContent = tag.name;
    button.setAttribute("aria-pressed", "false");
    button.addEventListener("click", () => {
      if (state.filterType === "tag" && state.filterTagId === tag.id) {
        state.filterType = "all";
        state.filterTagId = null;
      } else {
        state.filterType = "tag";
        state.filterTagId = tag.id;
      }
      updateFilterControls();
      renderLibrary();
    });
    tagFilters.append(button);
  });

  updateFilterControls();
}

function createCard(video) {
  const card = document.createElement("article");
  card.className = "card";

  const button = document.createElement("button");
  button.type = "button";
  button.className = "card__button";
  button.dataset.videoId = video.id;
  button.setAttribute("aria-label", `播放 ${video.title}`);

  const thumb = document.createElement("span");
  thumb.className = `card__thumb tone-${toneFor(video.id)}`;
  thumb.setAttribute("aria-hidden", "true");

  const initial = document.createElement("span");
  initial.className = "card__initial";
  initial.textContent = (video.title || "?").trim().slice(0, 1).toUpperCase() || "?";

  const playGlyph = document.createElement("span");
  playGlyph.className = "card__play";
  playGlyph.textContent = "▶";

  thumb.append(initial, playGlyph);

  const body = document.createElement("span");
  body.className = "card__body";

  const title = document.createElement("span");
  title.className = "card__title";
  title.textContent = video.title;

  const meta = document.createElement("span");
  meta.className = "card__meta";
  const sizeLabel = document.createElement("span");
  sizeLabel.textContent = formatBytes(video.fileSize);
  const dot = document.createElement("span");
  dot.textContent = "·";
  const playLabel = document.createElement("span");
  playLabel.textContent = `${video.playCount} 次播放`;
  meta.append(sizeLabel, dot, playLabel);

  if (video.isFavorite) {
    const star = document.createElement("span");
    star.className = "card__star";
    star.textContent = "★";
    star.title = "已收藏";
    meta.append(star);
  }

  body.append(title, meta);

  const names = tagNames(video);
  if (names.length > 0) {
    const tags = document.createElement("span");
    tags.className = "card__tags";
    names.slice(0, 2).forEach((name) => {
      const chip = document.createElement("span");
      chip.className = "card__tag";
      chip.textContent = name;
      tags.append(chip);
    });
    if (names.length > 2) {
      const more = document.createElement("span");
      more.className = "card__tag";
      more.textContent = `+${names.length - 2}`;
      tags.append(more);
    }
    body.append(tags);
  }

  button.append(thumb, body);
  card.append(button);
  return card;
}

function renderLibrary() {
  const videos = getVisibleVideos();
  const total = state.videos.length;
  const hasFilters =
    state.query.trim() !== "" || state.filterType !== "all";

  videoCount.textContent =
    videos.length === total
      ? `${total} 个视频`
      : `${videos.length} / ${total} 个视频`;

  videoGrid.textContent = "";
  const fragment = document.createDocumentFragment();
  videos.forEach((video) => fragment.append(createCard(video)));
  videoGrid.append(fragment);

  const isEmpty = videos.length === 0;
  emptyState.hidden = !isEmpty || !state.hasLoaded;
  videoGrid.hidden = isEmpty;

  if (isEmpty) {
    emptyMessage.textContent = hasFilters
      ? "没有匹配的视频，试试清除搜索或筛选条件。"
      : "在桌面端导入视频后，这里会自动出现。";
  }
}

function showLoading(isLoading) {
  state.loading = isLoading;
  refreshButton.disabled = isLoading;
  refreshButton.textContent = isLoading ? "刷新中…" : "刷新";
  loadingState.hidden = !isLoading || state.hasLoaded;
}

function showError(message) {
  errorState.hidden = false;
  errorMessage.textContent = message;
  loadingState.hidden = true;
  videoGrid.hidden = true;
  emptyState.hidden = true;
}

function hideError() {
  errorState.hidden = true;
}

async function loadLibrary() {
  if (state.loading) {
    return;
  }

  hideError();
  showLoading(true);

  try {
    const response = await fetch("/api/library", { cache: "no-store" });
    if (!response.ok) {
      throw new Error(`服务器返回 ${response.status}`);
    }

    const payload = await response.json();
    state.videos = Array.isArray(payload.videos) ? payload.videos : [];
    state.tags = Array.isArray(payload.tags) ? payload.tags : [];
    if (state.filterType === "tag" && !state.tags.some((tag) => tag.id === state.filterTagId)) {
      state.filterType = "all";
      state.filterTagId = null;
    }
    state.hasLoaded = true;
    renderTagFilters();
    renderLibrary();
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    showError(`无法读取媒体库：${message}。请确认桌面端应用仍在运行。`);
  } finally {
    showLoading(false);
  }
}

function updatePlayerControls() {
  const total = state.queue.length;
  const position = state.queueIndex + 1;
  prevButton.disabled = state.queueIndex <= 0;
  nextButton.disabled = state.queueIndex >= total - 1;
  queuePosition.textContent = total > 0 ? `${position} / ${total}` : "";
}

function openPlayer(videoId) {
  const queue = getVisibleVideos().map((video) => video.id);
  const index = queue.indexOf(videoId);
  if (index === -1) {
    return;
  }

  state.queue = queue;
  state.queueIndex = index;
  showVideoAt(index);
}

function showVideoAt(index) {
  const videoId = state.queue[index];
  const video = videoId ? findVideo(videoId) : null;
  if (!video) {
    return;
  }

  state.queueIndex = index;
  state.playRecorded = false;

  libraryView.hidden = true;
  playerView.hidden = false;
  playerError.hidden = true;
  playerStage.classList.remove("has-error");
  playerTitle.textContent = video.title;

  const names = tagNames(video);
  playerSub.textContent = names.length
    ? `${formatBytes(video.fileSize)} · ${names.join(" · ")}`
    : formatBytes(video.fileSize);

  document.title = `${video.title} · HHub`;

  player.src = `/api/videos/${encodeURIComponent(video.id)}/stream`;
  player.load();

  const playPromise = player.play();
  if (playPromise && typeof playPromise.catch === "function") {
    playPromise.catch(() => {
      // 浏览器可能拦截自动播放，用户可手动点击播放器。
    });
  }

  updatePlayerControls();
  window.scrollTo({ top: 0, behavior: "smooth" });
}

function closePlayer() {
  player.pause();
  player.removeAttribute("src");
  player.load();
  playerError.hidden = true;
  playerStage.classList.remove("has-error");
  libraryView.hidden = false;
  playerView.hidden = true;
  document.title = "HHub · 局域网播放";
  state.queue = [];
  state.queueIndex = -1;
  renderLibrary();
}

async function recordPlay(videoId) {
  try {
    const response = await fetch(
      `/api/videos/${encodeURIComponent(videoId)}/play`,
      { method: "POST", keepalive: true },
    );
    if (!response.ok) {
      return;
    }
    const payload = await response.json();
    const video = findVideo(videoId);
    if (video && typeof payload.playCount === "number") {
      video.playCount = payload.playCount;
    }
  } catch (error) {
    // 统计失败不影响播放。
  }
}

function currentVideoId() {
  return state.queue[state.queueIndex] || null;
}

player.addEventListener("play", () => {
  if (state.playRecorded) {
    return;
  }
  const videoId = currentVideoId();
  if (!videoId) {
    return;
  }
  state.playRecorded = true;
  recordPlay(videoId);
});

player.addEventListener("error", () => {
  if (playerView.hidden) {
    return;
  }
  playerStage.classList.add("has-error");
  playerError.hidden = false;
});

player.addEventListener("ended", () => {
  if (!state.autoplay) {
    return;
  }
  if (state.queueIndex + 1 < state.queue.length) {
    showVideoAt(state.queueIndex + 1);
  }
});

backButton.addEventListener("click", closePlayer);

prevButton.addEventListener("click", () => {
  if (state.queueIndex > 0) {
    showVideoAt(state.queueIndex - 1);
  }
});

nextButton.addEventListener("click", () => {
  if (state.queueIndex + 1 < state.queue.length) {
    showVideoAt(state.queueIndex + 1);
  }
});

autoplayToggle.addEventListener("change", () => {
  state.autoplay = autoplayToggle.checked;
});

filterAll.addEventListener("click", () => {
  state.filterType = "all";
  state.filterTagId = null;
  updateFilterControls();
  renderLibrary();
});

filterFavorite.addEventListener("click", () => {
  if (state.filterType === "favorite") {
    state.filterType = "all";
    state.filterTagId = null;
  } else {
    state.filterType = "favorite";
    state.filterTagId = null;
  }
  updateFilterControls();
  renderLibrary();
});

searchInput.addEventListener("input", () => {
  state.query = searchInput.value;
  renderLibrary();
});

sortSelect.addEventListener("change", () => {
  state.sort = sortSelect.value;
  renderLibrary();
});

refreshButton.addEventListener("click", () => {
  loadLibrary();
});

retryButton.addEventListener("click", () => {
  loadLibrary();
});

videoGrid.addEventListener("click", (event) => {
  const target = event.target.closest("[data-video-id]");
  if (!target) {
    return;
  }
  openPlayer(target.dataset.videoId);
});

window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !playerView.hidden) {
    closePlayer();
  }
});

loadLibrary();
