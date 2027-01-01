#!/bin/sh
# ov.sh TAG: render front, side and back of body_cage.json and overlay each on its Richer plate.
set -e
R=../../assets/source/soldier/references
../../target/release/examples/mesh_do body_cage.json "[{\"command\":\"render_view\",\"part\":\"body\",\"yaw\":0,\"size\":1024,\"center\":[0,0.89,0],\"extent\":0.95,\"png\":\"ovr_f.png\"},{\"command\":\"render_view\",\"part\":\"body\",\"yaw\":90,\"size\":1024,\"center\":[0,0.89,0],\"extent\":0.95,\"png\":\"ovr_s.png\"},{\"command\":\"render_view\",\"part\":\"body\",\"yaw\":180,\"size\":1024,\"center\":[0,0.89,0],\"extent\":0.95,\"png\":\"ovr_b.png\"}]" --no-save > /dev/null
cargo run -q --release -p genos-character-outfit --bin plate-overlay -- --render ovr_f.png --center-y 0.89 --extent 0.95 --plate $R/anatomy_richer_topography_front.jpg --crown-row ${FC:-289} --sole-row ${FS:-2325} --centre-col ${FX:-965} --out ov_f_$1.png
cargo run -q --release -p genos-character-outfit --bin plate-overlay -- --render ovr_s.png --center-y 0.89 --extent 0.95 --plate $R/anatomy_richer_topography_side.jpg --crown-row ${SC:-270} --sole-row ${SS:-2290} --centre-col ${SX:-903} --mirror --out ov_s_$1.png
cargo run -q --release -p genos-character-outfit --bin plate-overlay -- --render ovr_b.png --center-y 0.89 --extent 0.95 --plate $R/anatomy_richer_topography_back.jpg --crown-row ${BC:-216} --sole-row ${BS:-2294} --centre-col ${BX:-1000} --out ov_b_$1.png
