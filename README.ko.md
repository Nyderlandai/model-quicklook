<p align="right"><a href="README.md" lang="en">English</a> · <a href="README.zh-CN.md" lang="zh-CN">简体中文</a> · <a href="README.ja.md" lang="ja">日本語</a> · <strong>한국어</strong></p>

# Model Quicklook

Windows에서 3D 모델을 빠르게 확인할 수 있는 뷰어입니다. 파일 탐색기에서 미리 보기로 모델을 찾고 창에 끌어 놓아 메시와 재질을 확인하세요.

**Windows 10 / 11 x64**　·　[설치 버전](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Setup-x64.exe)　·　[포터블 버전](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/Model-Quicklook-1.5.0-Portable-x64.exe)　·　[SHA-256](https://github.com/Nyderlandai/model-quicklook/releases/download/v1.5.0/SHA256SUMS.txt)

## 한국어로 전환하기

처음 실행하면 영어로 표시됩니다. 오른쪽 위의 톱니바퀴를 클릭하고 **Language → 한국어**를 선택하세요. 즉시 적용되고 다음 실행에도 유지됩니다. 영어, 중국어 간체, 일본어도 선택할 수 있습니다. **자동 (Windows)**을 선택하면 시작할 때 Windows 표시 언어를 따릅니다. 지원하지 않는 언어는 영어로 표시됩니다.

![한국어 설정 화면](docs/settings-ko.png)

## 기본 조작

- **열기**　왼쪽 위의 ‘모델 열기’ 또는 Ctrl + O를 사용하세요. 누락된 텍스처는 상단의 ‘다시 연결’에서 지정할 수 있습니다.
- **시점**　왼쪽 버튼을 누른 채 드래그하면 회전하고 오른쪽 버튼으로 드래그하면 이동합니다. 휠로 확대하거나 축소하세요. 오른쪽 위 큐브로 방향을 바꾸고 F로 화면에 맞추거나 Home으로 원근 보기를 복원할 수 있습니다.
- **표시**　1은 재질, 2는 솔리드, 3은 와이어, 4는 오버레이입니다. G로 그리드를 켜거나 끕니다.
- **애니메이션**　하단에서 클립을 선택하고 스페이스바로 재생하거나 일시 정지하세요.
- **파일 탐색기**　설치 버전에서 미리 보기를 켜고 파일 탐색기를 큰 아이콘 또는 아주 큰 아이콘으로 설정하세요.

## 지원 형식 및 속도

GLB, glTF, FBX, OBJ, STL, PLY에 더해 1.5.0에서는 **3MF, DAE, 3DS, OFF**의 정적 메시를 지원합니다. 3DS와 MAX는 서로 다른 형식입니다. 3MF 출력 경로와 DAE 애니메이션은 표시하지 않습니다.

삼각형 80,640개의 STL 파일을 열어 첫 프레임 그리기 명령을 기록하기까지 걸린 시간의 중앙값은 **29ms**였습니다. 프로그램 시작 시간과 화면 표시 지연은 제외했습니다. [측정 환경과 지원 범위](README.md#performance)를 참고하세요.

[소스 빌드](README.md#build-from-source)　·　[MIT 라이선스](LICENSE)　·　[글꼴 라이선스](assets/fonts/OFL.txt)
