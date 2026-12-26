# API reference

Made from the comments in the code.

- [**da_core**](api/da_core/index.html): the network itself, generated networks, and
  repeatable random numbers. No GPU or UI.
- [**da_io**](api/da_io/index.html): imports files, and saves and opens projects.
- [**da_analysis**](api/da_analysis/index.html): lays networks out in space. More
  analysis comes here.
- [**da_render**](api/da_render/index.html): draws networks with wgpu, finds the node
  under the pointer, and holds the camera.
- [**da_repo**](api/da_repo/index.html): reads Git, Mercurial, Subversion and CVS
  repositories, and finds what files import.
- [**da_app**](api/da_app/index.html): the window that both apps share. An app is a
  `Product`, which says what it opens and adds.
- [**data_analyzer**](api/data_analyzer/index.html) and
  [**repo_analyzer**](api/repo_analyzer/index.html): the apps.
