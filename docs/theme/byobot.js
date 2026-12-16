(() => {
    const html = document.documentElement;
    const dark = () => ["coal", "navy", "ayu"].some(t => html.classList.contains(t));
    const toggle = document.getElementById("mdbook-theme-toggle");
    toggle.title = "Switch between light and dark";
    toggle.setAttribute("aria-label", toggle.title);
    toggle.addEventListener("click", e => {
        e.stopImmediatePropagation();
        document.getElementById(dark() ? "mdbook-theme-light" : "mdbook-theme-navy").click();
    }, true);

    document.querySelector(".menu-title").innerHTML = `<a href="${path_to_root}index.html" aria-label="byobot docs home"></a>`;

    const title = href => {
        const link = [...document.querySelectorAll("#mdbook-sidebar a")].find(a => a.getAttribute("href") === href);
        return link && link.textContent;
    };
    for (const a of document.querySelectorAll(".mobile-nav-chapters")) {
        const name = title(a.getAttribute("href"));
        const direction = a.classList.contains("next") ? "Next" : "Previous";
        if (name) a.insertAdjacentHTML("beforeend", `<span class="direction">${direction}</span><span>${name}</span>`);
    }

    const active = document.querySelector("#mdbook-sidebar a.active");
    const h1 = document.querySelector(".content main > h1:first-child");
    let item = active && active.closest("li");
    while (item && !item.classList.contains("part-title")) item = item.previousElementSibling;
    if (item && h1) h1.insertAdjacentHTML("beforebegin", `<p class="eyebrow">${item.textContent}</p>`);
})();
