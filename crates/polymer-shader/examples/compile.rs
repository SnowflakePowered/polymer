use std::collections::BTreeSet;
use std::path::PathBuf;

use polymer_shader::{ShaderCode, ShaderModule, ShaderModuleDescriptor};

const VERTEX: &str = "uniform highp mat4 qt_Matrix;
attribute highp vec4 qt_Vertex;
attribute highp vec2 qt_MultiTexCoord0;
varying highp vec2 qt_TexCoord0;
void main() {
    qt_TexCoord0 = qt_MultiTexCoord0;
    gl_Position = qt_Matrix * qt_Vertex;
}
";

const FRAGMENT: &str = "varying highp vec2 qt_TexCoord0;
uniform sampler2D source;
uniform lowp float qt_Opacity;
void main() {
    gl_FragColor = texture2D(source, qt_TexCoord0) * qt_Opacity;
}
";

fn main() {
    let mut args = std::env::args().skip(1);
    let directory = PathBuf::from(args.next().expect("usage: compile <directory> [--wgsl]"));
    let wgsl = args.next().as_deref() == Some("--wgsl");
    let stems: BTreeSet<PathBuf> = std::fs::read_dir(&directory)
        .expect("readable directory")
        .filter_map(|entry| entry.ok().map(|entry| entry.path().with_extension("")))
        .collect();
    let mut passed = 0;
    for stem in &stems {
        let read = |extension: &str, fallback: &str| {
            std::fs::read_to_string(stem.with_extension(extension))
                .unwrap_or_else(|_| fallback.to_owned())
        };
        let (vertex, fragment) = (read("vert", VERTEX), read("frag", FRAGMENT));
        let module = ShaderModule::new(&ShaderModuleDescriptor {
            label: None,
            code: ShaderCode::GlslEs100 {
                vertex: &vertex,
                fragment: &fragment,
            },
        });
        let name = stem.file_name().unwrap_or_default().to_string_lossy();
        let ok = module.compilation_info().is_empty() && module.modules().len() == 2;
        passed += usize::from(ok);
        println!("{} {name}", if ok { "PASS" } else { "FAIL" });
        for message in module.compilation_info() {
            println!(
                "    {:?} {:?} {}:{} {}",
                message.kind, message.stage, message.line_num, message.line_pos, message.message
            );
        }
        if ok {
            let reflection = module.reflect();
            for binding in &reflection.bindings {
                println!(
                    "    @group({}) @binding({}) {} {:?}",
                    binding.group, binding.binding, binding.name, binding.kind
                );
            }
            for attribute in &reflection.attributes {
                println!(
                    "    @location({}) {}: {}",
                    attribute.location, attribute.name, attribute.ty
                );
            }
        }
        for compiled in module.modules() {
            let code = compiled
                .wgsl()
                .unwrap_or_else(|error| format!("wgsl-out failed: {error}"));
            let round_trip = ShaderModule::new(&ShaderModuleDescriptor {
                label: None,
                code: ShaderCode::Wgsl(&code),
            });
            for message in round_trip.compilation_info() {
                println!(
                    "    wgsl round trip: {}:{} {}",
                    message.line_num, message.line_pos, message.message
                );
            }
            if wgsl {
                println!("{code}");
            }
        }
    }
    println!("{passed}/{} compiled", stems.len());
}
