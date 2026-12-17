struct Glyph { rect:vec4<f32>, char_index:u32, in_progress:f32, out_progress:f32, loop_phase:f32, karaoke_fill:f32, beat_energy:f32, preset:u32, flags:u32, color:vec4<f32>, effects:vec4<f32>, uv_screen:vec4<f32>, cluster:vec4<f32> }
@group(0) @binding(0) var coverage:texture_2d<f32>;
@group(0) @binding(1) var linear_sampler:sampler;
@group(0) @binding(2) var<storage,read> glyphs:array<Glyph>;
struct V { @builtin(position) position:vec4<f32>, @location(0) uv:vec2<f32>, @location(1) local:vec2<f32>, @location(2) @interpolate(flat) index:u32, @location(3) alpha:f32 }
@vertex fn vs(@builtin(vertex_index) v:u32,@builtin(instance_index) i:u32)->V {
 let corners = array<vec2<f32>,6>(vec2(0.,0.),vec2(1.,0.),vec2(0.,1.),vec2(0.,1.),vec2(1.,0.),vec2(1.,1.));
 let c = corners[v];
 let g = glyphs[i];
 let size = g.uv_screen.zw;
 let original = g.rect.xy + c * g.rect.zw;
 let pivot = g.cluster.xy + g.cluster.zw * 0.5;
 let ain = g.flags & 15u;
 let aout = (g.flags >> 4u) & 15u;
 let aloop = (g.flags >> 8u) & 15u;
 let enter = g.in_progress;
 let leave = g.out_progress;
 let phase = g.loop_phase * 6.283185 + g.effects.z * 0.3;
 let pulse = select(sin(phase), g.beat_energy, (g.flags & 4096u) != 0u);
 var p = original;
 var alpha = 1.;
 var scale = 1.;
 if ain != 0u { alpha *= enter; }
 if aout != 0u { alpha *= 1. - leave; }
 if ain == 2u { p.y += (1.-enter) * g.cluster.w; }
 if aout == 2u { p.y -= leave * g.cluster.w; }
 if ain == 3u { scale *= enter; }
 if aout == 3u { scale *= 1.-leave; }
 if ain == 4u { alpha *= step(g.effects.w, enter); }
 if aout == 4u { alpha *= 1.-step(1.-g.effects.w, leave); }
 if ain == 5u { p.y += pulse * g.cluster.w * (1.-enter) * 0.2; }
 if aout == 5u { p.y += pulse * g.cluster.w * leave * 0.2; }
 if aloop == 5u { p.y += pulse * g.cluster.w * 0.065; }
 if aloop == 2u { p.x += pulse * g.cluster.w * 0.05; }
 if aloop == 3u { scale *= 1. + pulse * 0.04; }
 if aloop == 1u { alpha *= 0.8 + 0.2 * pulse; }
 if aloop == 4u { alpha *= step(g.effects.w, 0.5 + pulse * 0.5); }
 p += (original - pivot) * (scale - 1.);
 var o:V;
 o.position = vec4(p.x/size.x*2.-1.,1.-p.y/size.y*2.,0.,1.);
 o.uv = (g.uv_screen.xy + c * g.rect.zw) / vec2<f32>(textureDimensions(coverage));
 o.local = (original - g.cluster.xy) / g.cluster.zw;
 o.index = i;
 o.alpha = alpha;
 return o;
}
@fragment fn fs(v:V)->@location(0) vec4<f32>{
 let g=glyphs[v.index];let mask=textureSample(coverage,linear_sampler,v.uv).a;let phase=g.loop_phase*6.283185;let x=v.local.x;let y=v.local.y;var color=pow(g.color.rgb,vec3(2.2));
 if g.preset==1u{color=vec3(1.6,0.85,0.15)*(0.7+0.4*sin(y*18.+phase))+vec3(pow(max(0.,sin(x*43.+y*31.+phase)),30.));}
 if g.preset==2u{color=vec3(0.25,0.75,1.5)*(0.8+1.4*pow(max(0.,sin(y*12.+phase)),12.));}
 if g.preset==3u{color=0.65+0.6*cos(vec3(0.,2.,4.)+x*8.+y*6.+phase);}
 if g.preset==4u{color=vec3(0.65,0.025,0.10)*(0.7+0.3*sin(x*25.+phase));}
 if g.preset==5u{color=vec3(0.7,0.85,1.)*(0.6+0.7*sin(x*9.+sin(y*8.+phase)));}
 if g.preset==6u{color=vec3(1.8,0.4,0.06)*(0.6+1.2*pow(max(0.,sin(x*38.-phase*3.+f32(g.char_index))),12.));}
 if g.preset==7u{color=vec3(0.6,0.7,0.95)*(0.6+0.4*sin(x*8.+sin(y*6.+phase)));}
 color=mix(color,vec3(1.5,1.05,0.12),select(0.,0.75,clamp(x,0.,0.99999)<g.karaoke_fill));color*=1.+g.effects.x*0.3+g.beat_energy*0.2;
 if ((g.flags>>8u)&15u)==6u{color*=1.+0.3*select(sin(phase),g.beat_energy,(g.flags&4096u)!=0u);}
 if (g.flags&15u)==6u {color*=1.+2.*(1.-g.in_progress);}
 if ((g.flags>>4u)&15u)==6u {color*=1.+2.*g.out_progress;}
 let a=mask*v.alpha*g.color.a;return vec4(color*a,a);
}
