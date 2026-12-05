export const FIXTURE_BLOG = `
<article class="post">
    <header class="post-header">
        <nav class="breadcrumb">
            <a href="#">Blog</a> <span class="sep">/</span>
            <a href="#">Tutorials</a>
        </nav>
        <h1>Getting Started with Web Development</h1>
        <div class="post-meta">
            <time>March 15, 2026</time>
            <span class="read-time">8 min read</span>
        </div>
        <div class="tags">
            <a href="#" class="tag">tutorial</a>
            <a href="#" class="tag">web</a>
            <a href="#" class="tag">beginner</a>
        </div>
    </header>
    <div class="post-body">
        <p>Web development is one of the most rewarding skills you can learn. Whether you're building a personal blog, a portfolio site, or a full web application, understanding the fundamentals gives you the power to bring ideas to life.</p>

        <h2>Setting Up Your Environment</h2>
        <p>Before writing any code, you'll need a few tools. A good text editor is essential — most developers use <strong>VS Code</strong>, but any editor that supports syntax highlighting will work.</p>

        <blockquote>
            <p>"The best time to start learning web development was yesterday. The second best time is now."</p>
        </blockquote>

        <h2>HTML: The Structure</h2>
        <p>HTML (HyperText Markup Language) provides the skeleton of every web page. Here's a simple example:</p>
        <pre><code>&lt;!DOCTYPE html&gt;
&lt;html&gt;
  &lt;head&gt;
    &lt;title&gt;My First Page&lt;/title&gt;
  &lt;/head&gt;
  &lt;body&gt;
    &lt;h1&gt;Hello, World!&lt;/h1&gt;
    &lt;p&gt;This is my first web page.&lt;/p&gt;
  &lt;/body&gt;
&lt;/html&gt;</code></pre>

        <h2>CSS: The Style</h2>
        <p>CSS (Cascading Style Sheets) controls how your HTML looks. You can change colors, fonts, spacing, and layout with just a few lines:</p>

        <ul>
            <li><strong>Colors</strong> — Use hex codes, RGB, or named colors</li>
            <li><strong>Typography</strong> — Control font family, size, weight, and line height</li>
            <li><strong>Layout</strong> — Flexbox and Grid make complex layouts simple</li>
        </ul>

        <h2>JavaScript: The Behavior</h2>
        <p>JavaScript brings your pages to life. It handles user interactions, fetches data from servers, and updates the page dynamically. Here's a simple example:</p>
        <pre><code>document.querySelector('button').addEventListener('click', () => {
  alert('You clicked the button!')
})</code></pre>

        <h3>Key Concepts</h3>
        <ol>
            <li>Variables and data types</li>
            <li>Functions and scope</li>
            <li>DOM manipulation</li>
            <li>Async programming with Promises</li>
        </ol>

        <p>With these three technologies — HTML, CSS, and JavaScript — you have everything you need to build modern web applications. The journey of a thousand sites begins with a single <code>&lt;div&gt;</code>.</p>
    </div>
    <nav class="post-nav" aria-label="Post navigation">
        <a href="#" class="post-nav-prev">&larr; Introduction to Programming</a>
        <a href="#" class="post-nav-next">Advanced CSS Techniques &rarr;</a>
    </nav>
</article>`

export const FIXTURE_WIKI = `
<div class="wiki-layout">
    <aside class="wiki-sidebar">
        <p class="wiki-sidebar-title">Getting Started</p>
        <ul class="wiki-tree">
            <li><a href="#" class="active">Installation</a></li>
            <li><a href="#">Configuration</a></li>
            <li><a href="#">First Steps</a></li>
        </ul>
        <p class="wiki-sidebar-title">Guides</p>
        <ul class="wiki-tree">
            <li><a href="#">Writing Content</a></li>
            <li><a href="#">Media Management</a></li>
            <li><a href="#">Customizing Themes</a>
                <ul class="subtree">
                    <li><a href="#">Colors</a></li>
                    <li><a href="#">Typography</a></li>
                    <li><a href="#">Layout</a></li>
                </ul>
            </li>
        </ul>
        <p class="wiki-sidebar-title">Reference</p>
        <ul class="wiki-tree">
            <li><a href="#">API Reference</a></li>
            <li><a href="#">CLI Commands</a></li>
            <li><a href="#">Configuration Options</a></li>
        </ul>
    </aside>
    <div class="wiki-content">
        <nav class="wiki-breadcrumb">
            <a href="#">Knowledge Base</a>
            <span class="sep">/</span>
            <a href="#">Getting Started</a>
            <span class="sep">/</span>
            <span>Installation</span>
        </nav>
        <h1 class="wiki-page-title">Installation</h1>
        <div class="post-body">
            <p>This guide walks you through installing and setting up the application on your system. The process takes about 5 minutes.</p>

            <h2>Prerequisites</h2>
            <p>Before installing, make sure you have the following:</p>
            <ul>
                <li>A modern operating system (Windows 10+, macOS 12+, or Linux)</li>
                <li>At least 512 MB of free disk space</li>
                <li>An internet connection for the initial setup</li>
            </ul>

            <h2>Download</h2>
            <p>Download the latest release from the <a href="#">releases page</a>. Choose the binary for your platform:</p>
            <table>
                <thead>
                    <tr><th>Platform</th><th>Architecture</th><th>Download</th></tr>
                </thead>
                <tbody>
                    <tr><td>Windows</td><td>x86_64</td><td><a href="#">sakka-windows-x64.zip</a></td></tr>
                    <tr><td>macOS</td><td>Apple Silicon</td><td><a href="#">sakka-macos-arm64.tar.gz</a></td></tr>
                    <tr><td>Linux</td><td>x86_64</td><td><a href="#">sakka-linux-x64.tar.gz</a></td></tr>
                </tbody>
            </table>

            <h2>Quick Start</h2>
            <p>After downloading, extract the archive and run the init command:</p>
            <pre><code>sakka init my-site
cd my-site
sakka serve</code></pre>
            <p>Open <code>http://localhost:4444</code> in your browser. You should see the default homepage.</p>

            <h2>Next Steps</h2>
            <p>Now that you have a running site, check out the <a href="#">Configuration</a> guide to customize your setup, or jump straight to <a href="#">Writing Content</a> to start creating posts.</p>
        </div>
    </div>
</div>`

export const FIXTURE_SPACE = `
<div class="home">
    <h1>Blog</h1>
    <p class="site-description">Thoughts on technology, design, and building for the web.</p>
    <div class="post-cards">
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Getting Started with Web Development</a></h3>
                <div class="post-card-meta">
                    <time>Mar 15, 2026</time>
                    <span class="read-time">8 min</span>
                </div>
                <p>Web development is one of the most rewarding skills you can learn.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Advanced CSS Techniques</a></h3>
                <div class="post-card-meta">
                    <time>Mar 12, 2026</time>
                    <span class="read-time">12 min</span>
                </div>
                <p>Take your stylesheets to the next level with modern CSS features.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Building REST APIs</a></h3>
                <div class="post-card-meta">
                    <time>Mar 10, 2026</time>
                    <span class="read-time">6 min</span>
                </div>
                <p>A practical guide to designing and implementing RESTful APIs.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Introduction to Rust</a></h3>
                <div class="post-card-meta">
                    <time>Mar 8, 2026</time>
                    <span class="read-time">10 min</span>
                </div>
                <p>Why Rust is gaining popularity and how to get started with it.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">The Art of Code Review</a></h3>
                <div class="post-card-meta">
                    <time>Mar 5, 2026</time>
                    <span class="read-time">5 min</span>
                </div>
                <p>How to give and receive code reviews that actually improve code quality.</p>
            </div>
        </article>
    </div>
</div>`

export const FIXTURE_HOME_HEAD = `
<div class="home">
    <section class="home-hero">
        <div class="home-hero-inner">
            <h1>Welcome to Sample Site</h1>
            <p class="home-hero-subtitle">A place for ideas, tutorials, and documentation.</p>
            <a href="#" class="home-hero-cta">Browse Posts</a>
        </div>
    </section>
    <section class="home-recent-posts">
        <h2>Recent Posts</h2>
        <div class="post-cards">
            <article class="post-card">
                <div class="post-card-body">
                    <h3><a href="#">Getting Started with Web Development</a></h3>
                    <div class="post-card-meta">
                        <time>Mar 15, 2026</time>
                        <span class="post-card-space">Blog</span>
                    </div>
                    <p>Web development is one of the most rewarding skills you can learn.</p>
                </div>
            </article>
            <article class="post-card">
                <div class="post-card-body">
                    <h3><a href="#">Advanced CSS Techniques</a></h3>
                    <div class="post-card-meta">
                        <time>Mar 12, 2026</time>
                        <span class="post-card-space">Blog</span>
                    </div>
                    <p>Take your stylesheets to the next level with modern CSS features.</p>
                </div>
            </article>
            <article class="post-card">
                <div class="post-card-body">
                    <h3><a href="#">Installation Guide</a></h3>
                    <div class="post-card-meta">
                        <time>Mar 10, 2026</time>
                        <span class="post-card-space">Wiki</span>
                    </div>
                    <p>Get up and running in under 5 minutes with this quick start guide.</p>
                </div>
            </article>
        </div>
    </section>`

// Static fallback for the spaces section — used only until the server fragment
// (the real home_spaces.html partial) loads, or if it is unavailable. Keep this
// on the universal card contract so the fallback render is faithful too.
export const FIXTURE_HOME_SPACES_FALLBACK = `
    <section class="home-spaces">
        <div class="space-grid space-grid--dominant">
            <a href="#" class="space-card sakka-card space-card--dominant" data-type="blog" data-archetype="dominant">
                <span class="card-body" data-face="none">
                    <span class="card-nameplate" data-mono="B"><span class="card-nameplate-text">Blog</span><span class="card-nameplate-tagline">Thoughts on technology and design</span></span>
                </span>
                <span class="card-title" data-source="name">Blog</span>
                <span class="card-desc" data-source="description">Thoughts on technology and design</span>
                <span class="card-footer" data-source="post_count">12 posts</span>
                <span class="card-footer" data-source="space_type">blog</span>
            </a>
            <a href="#" class="space-card sakka-card space-card--dominant" data-type="wiki" data-archetype="dominant">
                <span class="card-body" data-face="none">
                    <span class="card-nameplate" data-mono="K"><span class="card-nameplate-text">Knowledge Base</span><span class="card-nameplate-tagline">Documentation and guides</span></span>
                </span>
                <span class="card-title" data-source="name">Knowledge Base</span>
                <span class="card-desc" data-source="description">Documentation and guides</span>
                <span class="card-footer" data-source="post_count">24 pages</span>
                <span class="card-footer" data-source="space_type">wiki</span>
            </a>
        </div>
    </section>`

export const AUTH_STYLES = `
    .auth-page {
      background: #0a0a0a; color: #fff; min-height: 100vh;
      display: flex; align-items: center; justify-content: center;
      font-family: 'Inter', ui-sans-serif, system-ui, sans-serif;
    }
    .auth-card {
      position: relative; z-index: 2; width: 380px; max-width: 90vw;
      background: var(--content-bg, var(--card-bg));
      border: 1px solid var(--border);
      border-radius: var(--content-radius, 0);
      padding: 2rem; text-align: center;
      color: var(--fg);
    }
    .auth-card .brand { font-size: 1.3rem; font-weight: 700; margin-bottom: 0.3rem; }
    .auth-card .subtitle { font-size: 0.8rem; color: var(--muted); margin-bottom: 1.5rem; }
    .auth-card .field { margin-bottom: 0.75rem; text-align: left; }
    .auth-card label { display: block; font-size: 0.7rem; font-weight: 500; color: var(--muted); margin-bottom: 0.3rem; }
    .auth-card input {
      width: 100%; padding: 0.55rem 0.65rem; font-size: 0.8rem;
      background: var(--code-bg); border: 1px solid var(--border);
      border-radius: 6px; color: var(--fg); outline: none;
    }
    .auth-card input:focus { border-color: var(--accent); }
    .auth-card .btn {
      display: block; width: 100%; padding: 0.65rem; margin-top: 1rem;
      font-size: 0.85rem; font-weight: 600; border: none; border-radius: 6px;
      cursor: pointer; transition: background 0.15s;
    }
    .auth-card .btn-primary { background: var(--accent); color: #fff; }
    /* Sign in text is white or black, whichever contrasts more with the accent.
       0.1791 is the accent luminance where both give 4.58:1. */
    @supports (color: color(from red srgb-linear clamp(0, r * 2, 1) g b)) {
      .auth-card .btn-primary {
        color: color(from var(--accent) srgb-linear
          clamp(0, (0.1791 - (0.2126 * r + 0.7152 * g + 0.0722 * b)) * 1000000, 1)
          clamp(0, (0.1791 - (0.2126 * r + 0.7152 * g + 0.0722 * b)) * 1000000, 1)
          clamp(0, (0.1791 - (0.2126 * r + 0.7152 * g + 0.0722 * b)) * 1000000, 1)
          / 1);
      }
    }
    .auth-card .btn-outline {
      background: transparent; border: 1px solid var(--border); color: var(--fg);
      margin-top: 0.5rem;
    }
    .auth-card .divider {
      display: flex; align-items: center; gap: 0.75rem; margin: 1rem 0;
      font-size: 0.7rem; color: var(--muted);
    }
    .auth-card .divider::before, .auth-card .divider::after {
      content: ''; flex: 1; height: 1px; background: var(--border);
    }
    .auth-card .logo {
      width: 56px; height: 56px; margin: 0 auto 0.75rem;
      background: var(--code-bg); border: 1px solid var(--border);
      border-radius: 12px; display: flex; align-items: center; justify-content: center;
      font-size: 1.5rem; font-weight: 500; color: var(--fg);
    }
    .auth-card .role-section {
      background: var(--code-bg); border: 1px solid var(--border);
      padding: 0.75rem; margin: 1rem 0; text-align: left; border-radius: 4px;
    }
    .auth-card .role-label { font-size: 0.6rem; text-transform: uppercase; letter-spacing: 0.08em; color: var(--muted); margin-bottom: 0.3rem; }
    .auth-card .role-badge {
      display: inline-block; padding: 0.1rem 0.4rem; font-size: 0.65rem; font-weight: 600;
      text-transform: uppercase; background: var(--code-bg); color: var(--muted);
      border: 1px solid var(--border);
    }
    .auth-card .expiry { font-size: 0.65rem; color: var(--muted); margin-top: 0.75rem; }
    .auth-card .link { font-size: 0.75rem; color: var(--accent); text-decoration: none; }
`

export const FIXTURE_LOGIN = `
<div class="auth-card">
    <div class="logo" aria-hidden="true">さ</div>
    <div class="brand">Sakka</div>
    <div class="subtitle">Sign in to continue</div>
    <button class="btn btn-outline">Sign in with passkey</button>
    <div class="divider">or</div>
    <div class="field">
        <label>Username</label>
        <input type="text" placeholder="admin" />
    </div>
    <div class="field">
        <label>Password</label>
        <input type="password" value="password123" />
    </div>
    <button class="btn btn-primary">Sign in</button>
</div>`

export const FIXTURE_REGISTER = `
<div class="auth-card">
    <div class="logo" aria-hidden="true">さ</div>
    <div class="brand">Sakka</div>
    <div class="subtitle">Create your account</div>
    <div class="field">
        <label>Username</label>
        <input type="text" />
    </div>
    <div class="field">
        <label>Password</label>
        <input type="password" />
    </div>
    <button class="btn btn-primary">Create account</button>
    <p style="margin-top:0.75rem"><a href="#" class="link">Already have an account? Sign in</a></p>
</div>`

export const FIXTURE_INVITE = `
<div class="auth-card">
    <div style="font-size:0.7rem;color:rgba(255,255,255,0.4);margin-bottom:1.25rem">You've been invited to join</div>
    <div class="logo">S</div>
    <div class="brand">Sakka Blog</div>
    <div class="subtitle">A place for ideas, tutorials, and documentation.</div>
    <div class="role-section">
        <div class="role-label">You're invited as</div>
        <div class="role-badge">Editor</div>
    </div>
    <button class="btn btn-primary" style="border:1px solid rgba(255,255,255,0.15);background:rgba(255,255,255,0.06)">Accept Invitation</button>
    <div class="expiry">Expires in 2 days, 14 hours</div>
</div>`
